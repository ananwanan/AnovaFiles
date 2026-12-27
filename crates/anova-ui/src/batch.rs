use crate::i18n::tr;
use crate::{AddBatchRule, ApplyBatch, CancelBatch, NextBatchRule, Shell, Tokens, chrome::button};
use anova_core::{BatchPlan, FileOperation, SelectionSnapshot, rename::*};
use gpui::{AppContext, Context, Entity, FocusHandle, Window, div, prelude::*, px, uniform_list};
use gpui_component::{
    Sizable,
    input::{Input, InputEvent, InputState},
};
use std::{
    sync::{Arc, Weak},
    time::Duration,
};

const TYPES: [&str; 13] = [
    "Prefix",
    "Suffix",
    "Insert",
    "Replace",
    "Remove first",
    "Remove last",
    "Range",
    "Trim",
    "Uppercase",
    "Lowercase",
    "Capitalize",
    "Number",
    "Template",
];
struct Draft {
    kind: &'static str,
    fields: [String; 5],
    scope: RenameScope,
    enabled: bool,
    case: bool,
    all: bool,
    regex: bool,
}
impl Draft {
    fn new(kind: &'static str) -> Self {
        let values = match kind {
            "Number" => ["1", "1", "4", "0", "_"],
            "Template" => ["{name}_{index:04}.{ext}", "", "", "", ""],
            "Insert" => ["", "0", "", "", ""],
            "Remove first" | "Remove last" => ["1", "", "", "", ""],
            "Range" => ["0", "1", "", "", ""],
            _ => [""; 5],
        };
        Self {
            kind,
            fields: values.map(str::to_owned),
            scope: if kind == "Template" {
                RenameScope::Full
            } else {
                RenameScope::Filename
            },
            enabled: true,
            case: true,
            all: true,
            regex: false,
        }
    }
    fn labels(&self) -> &'static [&'static str] {
        match self.kind {
            "Prefix" | "Suffix" => &["Text"],
            "Insert" => &["Text", "Position (0 = start)"],
            "Replace" => &["Find", "Replace with"],
            "Number" => &[
                "Start",
                "Step",
                "Zero padding",
                "Position (blank = end)",
                "Separator",
            ],
            "Template" => &["Template"],
            "Range" => &["Start (0-based)", "Count"],
            "Remove first" | "Remove last" => &["Count"],
            _ => &[],
        }
    }
    fn rule(&self) -> Result<RenameRule, String> {
        use RenamePattern::*;
        let f = &self.fields;
        let number = |i: usize| {
            f[i].parse::<usize>()
                .map_err(|_| ui_format!("Invalid {}", "{}无效", tr(self.labels()[i])))
        };
        let pattern = match self.kind {
            "Prefix" => Prefix(f[0].clone()),
            "Suffix" => Suffix(f[0].clone()),
            "Insert" => Insert {
                position: number(1)?,
                text: f[0].clone(),
            },
            "Replace" => Replace {
                find: f[0].clone(),
                with: f[1].clone(),
                case_sensitive: self.case,
                all: self.all,
                regex: self.regex,
            },
            "Remove first" => RemoveFirst(number(0)?),
            "Remove last" => RemoveLast(number(0)?),
            "Range" => RemoveRange {
                start: number(0)?,
                count: number(1)?,
            },
            "Trim" => Trim,
            "Uppercase" => Uppercase,
            "Lowercase" => Lowercase,
            "Capitalize" => Capitalize,
            "Number" => Number {
                start: f[0].parse().map_err(|_| tr("Invalid start"))?,
                step: f[1].parse().map_err(|_| tr("Invalid step"))?,
                width: number(2)?,
                position: if f[3].is_empty() {
                    usize::MAX
                } else {
                    number(3)?
                },
                separator: f[4].clone(),
            },
            "Template" => Template(f[0].clone()),
            _ => return Err(tr("Unknown rule").into()),
        };
        Ok(RenameRule {
            enabled: self.enabled,
            scope: self.scope,
            pattern,
        })
    }
}

struct Preview {
    plan: Arc<BatchPlan>,
    changed: Vec<usize>,
    conflicts: Vec<usize>,
    summary: String,
    applicable: bool,
}
impl Preview {
    fn build(plan: BatchPlan, token: &Weak<()>) -> Result<Self, String> {
        let mut changed = Vec::new();
        let mut conflicts = Vec::new();
        let mut invalid = 0;
        for (i, row) in plan.plan.entries.iter().enumerate() {
            if i % 256 == 0 && token.strong_count() == 0 {
                return Err(tr("Cancelled").into());
            }
            if row.changed() {
                changed.push(i)
            }
            if let Some(reason) = &row.conflict {
                conflicts.push(i);
                invalid += usize::from(matches!(reason, RenameConflict::Invalid(_)));
            }
        }
        let n = plan.plan.entries.len();
        let summary = ui_format!(
            "Selected {n}   ·   Changed {}   ·   Unchanged {}   ·   Conflicts {}   ·   Invalid {invalid}",
            "已选 {n} 项   ·   更改 {} 项   ·   未更改 {} 项   ·   冲突 {} 项   ·   无效 {invalid} 项",
            changed.len(),
            n - changed.len(),
            conflicts.len() - invalid
        );
        let applicable = plan.plan.can_apply();
        Ok(Self {
            plan: Arc::new(plan),
            changed,
            conflicts,
            summary,
            applicable,
        })
    }
    fn rows(&self, filter: &str) -> Option<&[usize]> {
        match filter {
            "Only changed" => Some(&self.changed),
            "Only conflicts" => Some(&self.conflicts),
            _ => None,
        }
    }
}

struct Request {
    edited: std::time::Instant,
    token: Weak<()>,
    selection: SelectionSnapshot,
    rules: Vec<RenameRule>,
}

pub(super) fn local_command(label: &'static str, zip: bool, count: usize) -> Option<&'static str> {
    if zip {
        return None;
    }
    Some(if label == "Rename" && count > 1 {
        "Batch Rename"
    } else {
        label
    })
}

fn current(token: &Weak<()>, generation: &Arc<()>) -> bool {
    token.ptr_eq(&Arc::downgrade(generation))
}

pub struct Editor {
    pub undo: Option<Arc<BatchPlan>>,
    fields: [Entity<InputState>; 5],
    focus: FocusHandle,
    selection: Option<SelectionSnapshot>,
    rules: Vec<Draft>,
    active: usize,
    filter: &'static str,
    generation: Arc<()>,
    queue: async_channel::Sender<Request>,
    preview: Option<Preview>,
    detail: Option<usize>,
    error: Option<String>,
}
impl Editor {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let fields = std::array::from_fn(|i| {
            let input = cx.new(|cx| InputState::new(window, cx));
            cx.subscribe(&input, move |s, input, event, cx| {
                if matches!(event, InputEvent::Change) && s.batch.active() {
                    let b = &mut s.batch;
                    let value = input.read(cx).value().to_string();
                    if b.rules[b.active].fields[i] != value {
                        b.rules[b.active].fields[i] = value;
                        b.refresh(cx)
                    }
                }
            })
            .detach();
            input
        });
        // One in-flight calculation and one replaceable pending request.
        let (queue, rx) = async_channel::bounded::<Request>(1);
        cx.spawn(async move |shell, cx| {
            while let Ok(request) = rx.recv().await {
                cx.background_executor()
                    .timer(Duration::from_millis(150).saturating_sub(request.edited.elapsed()))
                    .await;
                let token = request.token;
                if token.strong_count() == 0 {
                    continue;
                }
                let worker = token.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        anova_fs::preview_batch(request.selection, request.rules, || {
                            worker.strong_count() == 0
                        })
                        .and_then(|p| Preview::build(p, &worker))
                    })
                    .await;
                if shell
                    .update(cx, |s, cx| {
                        let b = &mut s.batch;
                        if !current(&token, &b.generation) {
                            cx.background_executor()
                                .spawn(async move { drop(result) })
                                .detach();
                            return;
                        }
                        match result {
                            Ok(p) => b.preview = Some(p),
                            Err(e) => b.error = Some(e),
                        }
                        cx.notify()
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            undo: None,
            fields,
            focus: cx.focus_handle(),
            selection: None,
            rules: vec![],
            active: 0,
            filter: "All",
            generation: Arc::new(()),
            queue,
            preview: None,
            detail: None,
            error: None,
        }
    }
    pub fn active(&self) -> bool {
        self.selection.is_some()
    }
    fn invalidate(&mut self, cx: &mut Context<Shell>) {
        self.generation = Arc::new(());
        self.detail = None;
        self.error = None;
        if let Some(old) = self.preview.take() {
            cx.background_executor()
                .spawn(async move { drop(old) })
                .detach()
        }
        cx.notify()
    }
    pub fn close(&mut self, cx: &mut Context<Shell>) {
        self.invalidate(cx);
        self.selection = None;
        self.rules.clear();
    }
    pub fn open(&mut self, selection: SelectionSnapshot, w: &mut Window, cx: &mut Context<Shell>) {
        self.selection = Some(selection);
        self.filter = "All";
        self.rules = vec![Draft::new("Prefix")];
        self.active = 0;
        self.load(w, cx);
        self.refresh(cx)
    }
    fn load(&self, w: &mut Window, cx: &mut Context<Shell>) {
        let rule = &self.rules[self.active];
        self.focus.focus(w);
        for (i, input) in self.fields.iter().enumerate() {
            input.update(cx, |state, cx| {
                state.set_value(rule.fields[i].clone(), w, cx);
                if i == 0 && !rule.labels().is_empty() {
                    state.focus(w, cx)
                }
            });
        }
    }
    fn refresh(&mut self, cx: &mut Context<Shell>) {
        self.invalidate(cx);
        let Some(selection) = self.selection.clone() else {
            return;
        };
        let rules = self
            .rules
            .iter()
            .enumerate()
            .filter(|(_, d)| d.enabled)
            .map(|(i, d)| {
                d.rule()
                    .map_err(|e| ui_format!("Rule {} · {e}", "规则 {} · {e}", i + 1))
            })
            .collect::<Result<Vec<_>, _>>();
        match rules {
            Ok(rules) => {
                if self
                    .queue
                    .force_send(Request {
                        edited: std::time::Instant::now(),
                        selection,
                        rules,
                        token: Arc::downgrade(&self.generation),
                    })
                    .is_err()
                {
                    self.error = Some(tr("Preview worker unavailable").into())
                }
            }
            Err(e) => self.error = Some(e),
        }
    }
}
impl Shell {
    fn batch_action(&mut self, action: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        let b = &mut self.batch;
        if !b.active() {
            return;
        }
        let i = b.active;
        let len = b.rules.len();
        let rule = &mut b.rules[i];
        let mut load = false;
        match action {
            "Cancel" => {
                b.close(cx);
                self.files_focus.focus(w);
                return;
            }
            "Apply" => {
                let Some(p) = b.preview.as_ref().filter(|p| p.applicable) else {
                    return;
                };
                let plan = p.plan.clone();
                b.close(cx);
                self.files_focus.focus(w);
                self.writes.center = true;
                self.submit("Batch Rename", FileOperation::BatchRename(plan), cx);
                return;
            }
            "All" | "Only changed" | "Only conflicts" => {
                b.filter = action;
                b.detail = None;
                cx.notify();
                return;
            }
            "Reset" => {
                b.rules = vec![Draft::new("Prefix")];
                b.active = 0;
                load = true
            }
            "Add rule" if len < 32 => {
                b.active = b.rules.len();
                b.rules.push(Draft::new("Prefix"));
                load = true
            }
            "Remove" => {
                b.rules.remove(i);
                if b.rules.is_empty() {
                    b.rules.push(Draft::new("Prefix"))
                }
                b.active = i.min(b.rules.len() - 1);
                load = true
            }
            "Move up" if i > 0 => {
                b.rules.swap(i, i - 1);
                b.active -= 1
            }
            "Move down" if i + 1 < len => {
                b.rules.swap(i, i + 1);
                b.active += 1
            }
            "Next" => {
                b.active = (i + 1) % b.rules.len();
                b.load(w, cx);
                cx.notify();
                return;
            }
            "Enabled" | "Disabled" => rule.enabled = !rule.enabled,
            "Case" => rule.case = !rule.case,
            "All matches" => rule.all = !rule.all,
            "Regex" => rule.regex = !rule.regex,
            "Filename only" => rule.scope = RenameScope::Filename,
            "Extension only" => rule.scope = RenameScope::Extension,
            "Full filename" => rule.scope = RenameScope::Full,
            kind if TYPES.contains(&kind) => {
                *rule = Draft::new(kind);
                load = true
            }
            _ => return,
        }
        if load {
            b.load(w, cx)
        }
        b.refresh(cx)
    }

    pub fn batch_view(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let t = Tokens::new(self.theme);
        let b = &self.batch;
        let r = &b.rules[b.active];
        let control = |label: &'static str, selected: bool| {
            button(label, label, t)
                .tab_index(0)
                .focus(|d| d.bg(t.focus).text_color(t.canvas))
                .when(selected, |d| d.bg(t.selection).text_color(t.accent))
                .on_click(cx.listener(move |s, _, w, cx| s.batch_action(label, w, cx)))
        };
        let group = || div().flex().flex_wrap().gap_1();
        let heading = |label: &'static str| div().text_color(t.muted).mt_2().child(tr(label));
        let mut left = div()
            .id("rules")
            .w(px(332.))
            .flex_shrink_0()
            .bg(t.panel)
            .p_3()
            .overflow_y_scroll()
            .child(
                group()
                    .child(control("Add rule", false))
                    .child(control("Remove", false))
                    .child(control("Reset", false)),
            )
            .children(b.rules.iter().enumerate().map(|(i, rule)| {
                div()
                    .id(("rule", i))
                    .tab_index(0)
                    .focus(|d| d.bg(t.focus).text_color(t.canvas))
                    .cursor_pointer()
                    .p_1()
                    .rounded_md()
                    .hover(|d| d.bg(t.hover))
                    .when(i == b.active, |d| d.bg(t.selection))
                    .when(!rule.enabled, |d| d.text_color(t.muted))
                    .child(format!(
                        "{}   {}{}",
                        i + 1,
                        tr(rule.kind),
                        if rule.enabled { "" } else { tr(" · disabled") }
                    ))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if i < s.batch.rules.len() {
                            s.batch.active = i;
                            s.batch.load(w, cx);
                            cx.notify()
                        }
                    }))
            }))
            .child(
                group()
                    .child(control(
                        if r.enabled { "Enabled" } else { "Disabled" },
                        r.enabled,
                    ))
                    .child(control("Move up", false))
                    .child(control("Move down", false)),
            )
            .child(heading("Rule type"))
            .child(group().children(TYPES.map(|kind| control(kind, kind == r.kind))))
            .child(heading("Apply to"))
            .child(
                group().children(
                    [
                        ("Filename only", RenameScope::Filename),
                        ("Extension only", RenameScope::Extension),
                        ("Full filename", RenameScope::Full),
                    ]
                    .map(|(label, scope)| control(label, r.scope == scope)),
                ),
            );
        if r.kind == "Replace" {
            left = left.child(
                group()
                    .child(control("Case", r.case))
                    .child(control("All matches", r.all))
                    .child(control("Regex", r.regex)),
            )
        }
        if r.kind == "Template" {
            left = left.child(heading("{name}  {ext}  {index:04}  {parent}  {date}"))
        }
        for (i, label) in r.labels().iter().enumerate() {
            left = left
                .child(heading(label))
                .child(Input::new(&b.fields[i]).small());
        }
        let p = b.preview.as_ref();
        let count = p.map_or(0, |p| {
            p.rows(b.filter)
                .map_or(p.plan.plan.entries.len(), <[usize]>::len)
        });
        let cell = || div().flex_1().min_w_0().truncate();
        let mut right = div()
            .flex()
            .flex_col()
            .min_w_0()
            .flex_1()
            .p_3()
            .gap_2()
            .child(
                group().children(
                    ["All", "Only changed", "Only conflicts"]
                        .map(|label| control(label, b.filter == label)),
                ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .text_color(t.muted)
                    .child(div().w(px(76.)).child(tr("Status")))
                    .child(cell().child(tr("Original name")))
                    .child(cell().child(tr("New name")))
                    .child(cell().child(tr("Conflict reason"))),
            );
        if let Some(error) = &b.error {
            right = right.child(div().text_color(t.error).child(format!("!  {}", tr(error))));
        } else if count == 0 {
            right = right.child(div().text_color(t.muted).child(if p.is_none() {
                tr("Calculating preview…")
            } else {
                tr("No matching rows")
            }));
        } else {
            right = right.child(
                uniform_list(
                    "batch-preview",
                    count,
                    cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                        let Some(p) = &s.batch.preview else {
                            return vec![];
                        };
                        range
                            .filter_map(|i| {
                                let index = match p.rows(s.batch.filter) {
                                    Some(rows) => *rows.get(i)?,
                                    None => i,
                                };
                                let row = p.plan.plan.entries.get(index)?;
                                let (status, color) = match &row.conflict {
                                    Some(RenameConflict::Invalid(_)) => (tr("! Invalid"), t.error),
                                    Some(_) => (tr("! Conflict"), t.error),
                                    None if row.changed() => (tr("Changed"), t.accent),
                                    None => (tr("Same"), t.muted),
                                };
                                Some(
                                    div()
                                        .id(("batch-entry", index))
                                        .w_full()
                                        .cursor_pointer()
                                        .hover(|d| d.bg(t.hover))
                                        .when(s.batch.detail == Some(index), |d| d.bg(t.selection))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.batch.detail = if s.batch.detail == Some(index) {
                                                None
                                            } else {
                                                Some(index)
                                            };
                                            cx.notify()
                                        }))
                                        .h(Tokens::ROW)
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .border_b_1()
                                        .border_color(t.border)
                                        .child(div().w(px(76.)).text_color(color).child(status))
                                        .child(cell().child(row.original.clone()))
                                        .child(cell().text_color(color).child(row.new_name.clone()))
                                        .child(
                                            cell().text_color(t.error).child(
                                                row.conflict
                                                    .as_ref()
                                                    .map(|reason| {
                                                        tr(&reason.to_string()).to_owned()
                                                    })
                                                    .unwrap_or_default(),
                                            ),
                                        ),
                                )
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .w_full()
                .flex_1()
                .min_h_0(),
            )
        }
        if let Some(row) = b.detail.and_then(|i| p?.plan.plan.entries.get(i)) {
            let mut detail = div()
                .id("batch-detail")
                .bg(t.surface)
                .p_2()
                .max_h(px(140.))
                .overflow_y_scroll()
                .child(div().child(ui_format!("From   {}", "原名称   {}", row.original)))
                .child(div().child(ui_format!("To       {}", "新名称   {}", row.new_name)));
            if let Some(reason) = &row.conflict {
                detail = detail.child(
                    div()
                        .text_color(t.error)
                        .child(tr(&reason.to_string()).to_owned()),
                )
            }
            right = right.child(detail)
        }
        let apply = if p.is_some_and(|p| p.applicable) {
            control("Apply", true).into_any_element()
        } else {
            button("apply-disabled", "Apply", t)
                .cursor_not_allowed()
                .text_color(t.disabled)
                .into_any_element()
        };
        let cancel = control("Cancel", false);
        let shortcuts = tr(
            "Ctrl+N  Add rule    ·    Ctrl+Tab  Next rule    ·    Ctrl+Enter  Apply    ·    Esc  Cancel",
        );
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .p_3()
            .bg(t.surface)
            .child(div().text_size(Tokens::HEADING).child(tr("Batch Rename")))
            .child(cell().text_color(t.muted).child(shortcuts));
        let footer = div()
            .flex()
            .items_center()
            .gap_3()
            .p_3()
            .bg(t.surface)
            .flex_shrink_0()
            .child(cell().child(p.map(|p| p.summary.clone()).unwrap_or_default()))
            .child(cancel)
            .child(apply);
        div()
            .key_context("Batch")
            .tab_group()
            .track_focus(&b.focus)
            .on_action(cx.listener(|s, _: &ApplyBatch, w, cx| s.batch_action("Apply", w, cx)))
            .on_action(cx.listener(|s, _: &CancelBatch, w, cx| s.batch_action("Cancel", w, cx)))
            .on_action(cx.listener(|s, _: &AddBatchRule, w, cx| s.batch_action("Add rule", w, cx)))
            .on_action(cx.listener(|s, _: &NextBatchRule, w, cx| s.batch_action("Next", w, cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(t.canvas)
            .text_color(t.text)
            .text_size(Tokens::TEXT)
            .child(header)
            .child(div().flex().flex_1().min_h_0().child(left).child(right))
            .child(footer)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_routing_refuses_zip_and_preserves_single_rename() {
        for command in ["Rename", "Batch Rename", "Undo batch"] {
            assert_eq!(local_command(command, true, 2), None);
        }
        assert_eq!(local_command("Rename", false, 1), Some("Rename"));
        assert_eq!(local_command("Rename", false, 2), Some("Batch Rename"));
    }
    #[test]
    fn preview_from_previous_edit_cannot_publish() {
        let first = Arc::new(());
        let token = Arc::downgrade(&first);
        assert!(current(&token, &first));
        let latest = Arc::new(());
        assert!(!current(&token, &latest));
        drop(first);
        assert_eq!(token.strong_count(), 0);
        assert!(!current(&token, &latest));
    }
    #[test]
    fn every_rule_has_a_parseable_editor_and_numbering_checks_bounds() {
        for kind in TYPES {
            assert!(Draft::new(kind).rule().is_ok())
        }
        let mut draft = Draft::new("Number");
        draft.fields[1] = "-2".into();
        draft.fields[3].clear();
        assert!(matches!(
            draft.rule().unwrap().pattern,
            RenamePattern::Number {
                step: -2,
                position: usize::MAX,
                ..
            }
        ));
        draft.fields[0] = "9223372036854775808".into();
        assert!(draft.rule().is_err());
    }
}

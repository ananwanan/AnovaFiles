//! Translate application-owned display text only. Commands, paths and saved data
//! retain their original values. Language selection is fixed for the process.
use std::sync::OnceLock;

static CHINESE: OnceLock<bool> = OnceLock::new();

fn select_language(requested: Option<&str>, system_chinese: bool) -> bool {
    match requested
        .map(str::trim)
        .and_then(|s| s.split(['-', '_']).next())
    {
        Some(lang) if lang.eq_ignore_ascii_case("zh") => true,
        Some(lang) if lang.eq_ignore_ascii_case("en") => false,
        _ => system_chinese,
    }
}

pub(crate) fn init() {
    let chinese = CHINESE.get_or_init(|| {
        #[cfg(windows)]
        let system = anova_fs::chinese_ui();
        #[cfg(not(windows))]
        let system = false;
        select_language(std::env::var("ANOVA_LANG").ok().as_deref(), system)
    });
    gpui_component::set_locale(if *chinese { "zh-CN" } else { "en" });
}

pub(crate) fn chinese() -> bool {
    CHINESE.get().copied().unwrap_or(false)
}

// Both templates are checked by Rust, including their named captures. Format
// only the active one, without treating interpolated user data as a key.
macro_rules! ui_format {
    ($en:literal, $zh:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::chinese() {
            format!($zh $(, $arg)*)
        } else {
            format!($en $(, $arg)*)
        }
    };
}

pub(crate) fn tr(text: &str) -> &str {
    if chinese() { zh_cn(text) } else { text }
}

// A recovery diagnostic starts with a fixed label. The remaining path can
// contain the separator or look like a command, so keep it verbatim.
pub(crate) fn recovery_line(line: &str) -> String {
    let (label, path) = line.split_once(" • ").unwrap_or(("", line));
    let prefix = if label.is_empty() {
        String::new()
    } else {
        format!("{} • ", tr(label))
    };
    prefix.chars().chain(path.chars()).take(180).collect()
}

pub(crate) fn file_error(error: &anova_core::FilesystemError) -> String {
    let operation = tr(error.operation);
    let source = error.source.to_string();
    let reason = tr(&source);
    if let Some(path) = &error.path {
        format!("{operation} ({}): {reason}", path.display())
    } else {
        format!("{operation}: {reason}")
    }
}

pub(crate) fn search_source(source: &str) -> String {
    if !chinese() {
        return source.to_owned();
    }
    if let Some(id) = source.strip_prefix("SQLite · indexed snapshot #") {
        return format!("SQLite · 索引快照 #{id}");
    }
    if let Some(note) = source.strip_prefix("Recursive · ") {
        return format!("递归 · {}", tr(note));
    }
    tr(source).to_owned()
}

// The v1 journal stores English summaries without paths. Keep the original
// records readable in either language and leave unfamiliar fields intact.
pub(crate) fn history(row: &str) -> String {
    if !chinese() {
        return row.to_owned();
    }
    history_zh(row)
}

fn history_zh(row: &str) -> String {
    if let Some(name) = row.strip_suffix(" - Interrupted (outcome unknown)") {
        return format!("{} - 已中断（结果未知）", zh_cn(name));
    }
    let Some((title, metrics)) = row.split_once(" | ") else {
        return row.to_owned();
    };
    let Some((name, state)) = title.rsplit_once(' ') else {
        return row.to_owned();
    };
    let mut result = format!("{} {} |", zh_cn(name), zh_cn(state));
    for word in metrics.split(' ') {
        result.push(' ');
        result.push_str(match word {
            "rows" => "行",
            "OK" => "成功",
            "failed" => "失败",
            "skipped" => "跳过",
            "restored" => "已恢复",
            "files," => "个文件，",
            "folders" => "个文件夹",
            "hashed," => "项已计算哈希，",
            "read" => "已读取",
            _ => word,
        });
    }
    result
}

fn zh_cn(text: &str) -> &str {
    match text {
        "Back (Alt+Left)" => "后退 (Alt+左箭头)",
        "Forward (Alt+Right)" => "前进 (Alt+右箭头)",
        "Parent folder (Alt+Up)" => "上级文件夹 (Alt+上箭头)",
        "Refresh (F5)" => "刷新 (F5)",
        "New item (Ctrl+N)" => "新建项目 (Ctrl+N)",
        "Copy (Ctrl+C)" => "复制 (Ctrl+C)",
        "Paste (Ctrl+V)" => "粘贴 (Ctrl+V)",
        "Rename (F2)" => "重命名 (F2)",
        "Move to Recycle Bin (Delete)" => "移至回收站 (Delete)",
        "Tasks and recovery (Ctrl+J)" => "任务与恢复 (Ctrl+J)",
        "Batch rename (Ctrl+Alt+R)" => "批量重命名 (Ctrl+Alt+R)",
        "File tools (Ctrl+Alt+T)" => "文件工具 (Ctrl+Alt+T)",
        "File tools" => "文件工具",
        "Tab to move through commands. Escape to return." => "按 Tab 切换命令，按 Esc 返回。",
        "Control+Enter to apply. Escape to cancel." => "按 Ctrl+Enter 应用，按 Esc 取消。",
        "Archive contents" => "压缩包内容",
        "Address" => "地址",
        "Search root" => "搜索根目录",
        "Minimum bytes" => "最小字节数",
        "Maximum bytes" => "最大字节数",
        "From date" => "起始日期",
        "To date" => "截止日期",
        "Loading" => "正在加载",
        "Updating" => "正在更新",
        "Left files" => "左侧文件",
        "Right files" => "右侧文件",
        "Selected" => "已选中",
        "Not selected" => "未选中",
        "File conflict" => "文件冲突",
        "Alt+S skips. Alt+K keeps both. Alt+R replaces. Escape cancels." => {
            "按 Alt+S 跳过，Alt+K 两者都保留，Alt+R 替换，Esc 取消。"
        }
        "Enter a name. Escape cancels." => "输入名称，按 Esc 取消。",
        "Cannot be undone. Escape cancels." => "此操作无法撤销，按 Esc 取消。",
        "Move to Recycle Bin" => "移至回收站",
        "Escape cancels." => "按 Esc 取消。",
        "File commands" => "文件操作",
        "Escape returns to the list." => "按 Esc 返回文件列表。",
        "Password required. Input is masked." => "请输入密码。输入内容已隐藏。",
        "Select the first part." => "请选择第一个分卷。",
        "Enter the destination folder." => "请输入目标文件夹。",
        "Enter a destination and filename." => "请输入目标位置和文件名。",
        "Enter part of a name." => "请输入名称的一部分。",
        "Tasks and recovery" => "任务与恢复",
        "Recovery • Ctrl+J" => "恢复 • Ctrl+J",
        "Copy details" => "复制详情",
        "Review" => "检查",
        "Mark reviewed" => "标记为已检查",
        "Copied recovery details" => "已复制恢复详情",
        "Marked reviewed. No data files changed." => "已标记为已检查。未更改任何数据文件。",
        "Recovery worker unavailable. Restart before writing." => {
            "恢复服务不可用，请重启应用后再写入。"
        }
        "Dismiss this record only after checking the files. No data files will change." => {
            "请检查文件后再关闭此记录。此操作不会更改任何数据文件。"
        }
        "Alt+Shift+D copies details • Alt+Shift+R reviews • Ctrl+J closes Tasks" => {
            "Alt+Shift+D 复制详情 • Alt+Shift+R 检查 • Ctrl+J 关闭任务"
        }
        "Copy or move" => "复制或移动",
        "Archive creation" => "创建压缩包",
        "Archive extraction" => "解压文件",
        "Removal" => "删除",
        "Report export" => "导出报告",
        "Duplicate recycling" => "将重复文件移至回收站",
        "Keeper" => "保留文件",
        "Original" => "原文件",
        "Recycle stage" => "回收暂存位置",
        "Journal" => "操作日志",
        "Source sample" => "源项目示例",
        "Target" => "目标",
        "Stage or backup" => "暂存或备份",
        "Check whether the new item exists before creating another." => {
            "请确认新项目是否已经存在，再决定是否重新创建。"
        }
        "Compare all sources and destinations. Preserve .anova-* stages and backups." => {
            "请比较所有源项目和目标项目，并保留 .anova-* 暂存文件和备份。"
        }
        "Check both names and verify the original file identity." => {
            "请检查新旧名称，并核实原文件的标识。"
        }
        "Keep the .jsonl map and all stages. Match each file ID before restoring names." => {
            "请保留 .jsonl 映射表和所有暂存文件。恢复名称前请逐一核对文件 ID。"
        }
        "Keep all inputs. Verify the archive and all volumes before use." => {
            "请保留所有源文件。使用前请验证压缩包及其所有分卷。"
        }
        "Check published files and .anova-* stages against the source archive." => {
            "请对照源压缩包核对已解压的文件和 .anova-* 暂存文件。"
        }
        "Check the original location, Recycle Bin and backups. Do not repeat removal." => {
            "请检查原位置、回收站和备份。请勿重复删除。"
        }
        "Check the report and any .anova-export-* backup before retrying." => {
            "重试前请检查报告和所有 .anova-export-* 备份。"
        }
        "Verify the keeper. Check the stage, original location and Recycle Bin." => {
            "请核实要保留的文件，并检查暂存位置、原位置和回收站。"
        }
        "Home" => "主页",
        "Desktop" => "桌面",
        "Downloads" => "下载",
        "Documents" => "文档",
        "Pictures" => "图片",
        "LOCATIONS" => "位置",
        "Network" => "网络",
        "Light mode" => "浅色模式",
        "Dark mode" => "深色模式",
        "Hide hidden files" => "不显示隐藏项",
        "Show hidden files" => "显示隐藏项",
        "Local Files" => "本地文件",
        "Name" => "名称",
        "Date modified" => "修改日期",
        "Type" => "类型",
        "Size" => "大小",
        "Location" => "位置",
        "Folder" => "文件夹",
        "Folder link" => "文件夹链接",
        "File" => "文件",
        "Link" => "链接",
        "Other" => "其他",
        "Search results" => "搜索结果",
        "Grid" => "网格",
        "Details" => "详细信息",
        "See search status above" => "请查看上方的搜索状态",
        "Updating view…" => "正在更新视图…",
        "Loading directory…" => "正在加载文件夹…",
        "Could not load directory" => "无法加载文件夹",
        "No readable entries" => "没有可读取的项目",
        "This directory is empty" => "此文件夹为空",
        "No matching files" => "没有匹配的文件",
        "Choose a local folder" => "请选择本地文件夹",
        "Size unavailable" => "大小未知",
        "Opening session..." => "正在打开会话…",
        "Session reader stopped" => "会话读取已停止",
        "Enter an absolute folder path" => "请输入文件夹的绝对路径",
        "Filter filenames" => "按文件名筛选",
        "Browser worker unavailable" => "文件浏览服务不可用",
        "Open directory" => "打开文件夹",
        "Read directory entry" => "读取文件夹项目",
        "List drives" => "列出驱动器",
        "100 tab limit reached" => "最多可打开 100 个标签页",
        "Duplicate" => "复制标签页",
        "Left" => "向左移动",
        "Right" => "向右移动",
        "Close" => "关闭",
        "Reopen" => "重新打开",
        "Dismiss" => "取消",
        "Single" => "单窗格",
        "Split" => "双窗格",
        "Hide preview" => "隐藏预览",
        "Preview" => "预览",
        "New" => "新建",
        "Cut" => "剪切",
        "Copy" => "复制",
        "Paste" => "粘贴",
        "Rename" => "重命名",
        "Delete" => "删除",
        "Batch Rename" => "批量重命名",
        "Tools" => "工具",
        "Archives" => "压缩包",
        "Create ZIP" => "创建 ZIP",
        "Extract ZIP" => "解压 ZIP",
        "Copy across" => "复制到另一侧",
        "Move across" => "移动到另一侧",
        "Drop" => "拖放",
        "Open" => "打开",
        "Create" => "创建",
        "Cancel" => "取消",
        "Save" => "保存",
        "New item" => "新建项目",
        "Create file" => "新建文件",
        "Create folder" => "新建文件夹",
        "Permanently delete" => "永久删除",
        "Recycle" => "移至回收站",
        "Replace" => "替换",
        "Skip" => "跳过",
        "Keep both" => "两者都保留",
        "Apply to all" => "应用于全部",
        "✓ Apply to all" => "✓ 应用于全部",
        "Replace merges these folders." => "选择替换将合并这两个文件夹。",
        "Copy · Shift to move" => "复制 · 按住 Shift 移动",
        "Shell drag failed" => "系统拖放失败",
        "Cancelling index. Close again after completion." => "正在取消索引，完成后请再次关闭窗口。",
        "Cancelling tools. Close again after completion." => {
            "正在取消工具任务，完成后请再次关闭窗口。"
        }
        "Cancelling tasks. Close again after completion." => "正在取消任务，完成后请再次关闭窗口。",
        "Worker unavailable" => "后台服务不可用",
        "Pending" => "等待中",
        "Running…" => "正在运行…",
        "Waiting for a conflict decision" => "等待处理冲突",
        "Undo batch" => "撤销批量重命名",
        "Complete" => "已完成",
        "Incomplete" => "未完成",
        "Selection changed. Command cancelled." => "所选项目已更改，操作已取消。",
        "Wait for the folder to load" => "请等待文件夹加载完成",
        "Wait for a local drive folder to load" => "请等待本地驱动器上的文件夹加载完成",
        "Select files or folders first" => "请先选择文件或文件夹",
        "Wait for the current rename to finish" => "请等待当前重命名操作完成",
        "No batch rename to undo in this session" => "本次会话中没有可撤销的批量重命名",
        "Cancelling…" => "正在取消…",
        "ZIP operations require regular files" => "ZIP 操作只支持普通文件",
        "Select one ZIP to extract or 1-256 files to pack in a loaded folder" => {
            "请在已加载的文件夹中选择一个 ZIP 解压，或选择 1 至 256 个文件打包"
        }
        "Wait for clipboard task" => "请等待剪贴板任务完成",
        "Clipboard empty" => "剪贴板为空",
        "Select one item" => "请选择一个项目",
        "Select files first" => "请先选择文件",
        "Choose two different, accessible folders first" => "请先选择两个不同且可访问的文件夹",
        "Tasks" => "任务",
        "Cancel scan" => "取消扫描",
        "Previous" => "上一个",
        "Next" => "下一个",
        "Resume" => "继续",
        "Pause" => "暂停",
        "Remove" => "移除",
        "Stop" => "停止",
        "Clear history" => "清空历史记录",
        "Retry" => "重试",
        "Recent tasks" => "最近的任务",
        "Cancelling..." => "正在取消…",
        "Cancel task" => "取消任务",
        "Running" => "运行中",
        "Paused" => "已暂停",
        "Waiting" => "等待中",
        "Cancelling" => "正在取消",
        "Completed" => "已完成",
        "Partial" => "部分完成",
        "Failed" => "失败",
        "Cancelled" => "已取消",
        "Filename" => "文件名",
        "Root or drive (blank = here)" => "路径（默认当前目录）",
        "Extension" => "扩展名",
        "Min bytes" => "最小字节数",
        "Max bytes" => "最大字节数",
        "From YYYY-MM-DD" => "起始 YYYY-MM-DD",
        "To YYYY-MM-DD" => "截止 YYYY-MM-DD",
        "Choose a folder" => "请选择文件夹",
        "Invalid byte count" => "字节数无效",
        "Invalid UTC date" => "UTC 日期无效",
        "Date outside 1601–9999" => "年份须在 1601 至 9999 之间",
        "Invalid date" => "日期无效",
        "Use an absolute root" => "请输入根目录的绝对路径",
        "Filename pattern exceeds 1024 UTF-8 bytes" => "文件名模式超过 1024 个 UTF-8 字节",
        "Extension exceeds 255 UTF-8 bytes" => "扩展名超过 255 个 UTF-8 字节",
        "Enter one extension, such as txt or .txt" => "请输入一个扩展名，例如 txt 或 .txt",
        "Min bytes exceeds Max bytes" => "最小字节数不能大于最大字节数",
        "From date is later than To date" => "起始日期不能晚于截止日期",
        "Truncated" => "结果已截断",
        "No matches" => "没有匹配项",
        "All names" => "全部名称",
        "Select one result" => "请选择一条结果",
        "Enter to search · Glob uses * and ? · Dates in UTC" => {
            "按 Enter 搜索 · 通配符支持 * 和 ? · 日期采用 UTC"
        }
        "Tree" => "包含子文件夹",
        "Folder only" => "仅当前文件夹",
        "Case" => "区分大小写",
        "Glob" => "通配符",
        "All" => "全部",
        "Folders" => "文件夹",
        "Files" => "文件",
        "Search" => "搜索",
        "Auto" => "自动",
        "Recursive" => "递归",
        "Index" => "索引",
        "Locate" => "定位",
        "Copy paths" => "复制路径",
        "No local data directory" => "找不到本地数据目录",
        "Indexing" => "正在建立索引",
        "Choose a folder or enter an absolute root" => "请选择文件夹或输入根目录的绝对路径",
        "Pending…" => "等待中…",
        "Resume index" => "继续索引",
        "Pause index" => "暂停索引",
        "Cancel index" => "取消索引",
        "Saves paths, names and metadata locally. Add the Root field or current folder." => {
            "路径、名称和元数据保存在本机。将添加指定的根目录，留空则添加当前文件夹。"
        }
        "Add folder" => "添加文件夹",
        "Clear index" => "清空索引",
        "all folders" => "所有文件夹",
        "Confirm" => "确认",
        "never" => "从未同步",
        "Refresh index" => "刷新索引",
        "Rebuild" => "重建",
        "Disable" => "禁用",
        "Enable" => "启用",
        "ready" => "就绪",
        "scanning" => "正在扫描",
        "stale" => "已过期",
        "disabled" => "已禁用",
        "failed" => "失败",
        "pending" => "等待中",
        "offline" => "离线",
        "Back to results" => "返回结果",
        "Quick Look   ·   Escape to return" => "快速查看   ·   按 Esc 返回",
        "Preview   ·   Alt+F6" => "预览   ·   Alt+F6",
        "Select one file" => "请选择一个文件",
        "Loading…" => "正在加载…",
        "MP4 · Silent video" => "MP4 · 无声视频",
        "WAV · Audio" => "WAV · 音频",
        "Enter to preview up to 5 seconds" => "按 Enter 预览，最长 5 秒",
        " · Truncated" => " · 已截断",
        "Empty file" => "空文件",
        "Shift+Click range   ·   Ctrl+C copy" => "Shift+单击选择范围   ·   Ctrl+C 复制",
        "Silent video   ·   Enter to stop" => "无声视频   ·   按 Enter 停止",
        "0 Fit   1 Actual   +/− Zoom   Arrows Pan" => {
            "0 适应窗口   1 原始大小   +/− 缩放   方向键平移"
        }
        "Invalid image" => "图像无效",
        "Unsupported" => "不支持此格式",
        "Binary" => "二进制文件",
        "Changed" => "已更改",
        "TooLarge" => "文件过大",
        "Corrupt" => "文件损坏",
        "Unavailable" => "服务不可用",
        "Prefix" => "前缀",
        "Suffix" => "后缀",
        "Insert" => "插入",
        "Remove first" => "删除开头",
        "Remove last" => "删除末尾",
        "Range" => "删除指定范围",
        "Trim" => "去除首尾空格",
        "Uppercase" => "转为大写",
        "Lowercase" => "转为小写",
        "Capitalize" => "首字母大写",
        "Number" => "编号",
        "Template" => "模板",
        "Text" => "文本",
        "Position (0 = start)" => "位置（0 为开头）",
        "Find" => "查找",
        "Replace with" => "替换为",
        "Start" => "起始值",
        "Step" => "步长",
        "Zero padding" => "补零位数",
        "Position (blank = end)" => "位置（留空为末尾）",
        "Separator" => "分隔符",
        "Start (0-based)" => "起始位置（从 0 开始）",
        "Count" => "字符数",
        "Invalid start" => "起始值无效",
        "Invalid step" => "步长无效",
        "Unknown rule" => "未知规则",
        "Preview worker unavailable" => "预览服务不可用",
        "Add rule" => "添加规则",
        "Reset" => "重置",
        " · disabled" => " · 已禁用",
        "Enabled" => "已启用",
        "Disabled" => "已禁用",
        "Move up" => "上移",
        "Move down" => "下移",
        "Rule type" => "规则类型",
        "Apply to" => "应用范围",
        "Filename only" => "仅主文件名",
        "Extension only" => "仅扩展名",
        "Full filename" => "完整文件名",
        "All matches" => "全部匹配项",
        "Regex" => "正则表达式",
        "Only changed" => "仅显示更改项",
        "Only conflicts" => "仅显示冲突项",
        "Status" => "状态",
        "Original name" => "原名称",
        "New name" => "新名称",
        "Conflict reason" => "冲突原因",
        "Calculating preview…" => "正在生成预览…",
        "No matching rows" => "没有匹配的项目",
        "! Invalid" => "! 无效",
        "! Conflict" => "! 冲突",
        "Same" => "未更改",
        "Apply" => "应用",
        "Duplicate destination" => "目标名称重复",
        "Destination already exists" => "目标已存在",
        "Ctrl+N  Add rule    ·    Ctrl+Tab  Next rule    ·    Ctrl+Enter  Apply    ·    Esc  Cancel" => {
            "Ctrl+N 添加规则   ·   Ctrl+Tab 下一条规则   ·   Ctrl+Enter 应用   ·   Esc 取消"
        }
        "MD5 legacy" => "MD5（旧版）",
        "SHA1 legacy" => "SHA1（旧版）",
        "Cancelling tools before shutdown" => "正在取消工具任务，完成后关闭",
        "Path cannot be copied losslessly as text" => "无法将此路径无损复制为文本",
        "Unknown" => "未知",
        "Expand all before marking or reviewing files" => "请先展开全部，再标记或检查文件",
        "Select a file to preview" => "请选择要预览的文件",
        "Hide" => "隐藏",
        "Rescan" => "重新扫描",
        "F6 results   •   Esc hide" => "F6 聚焦结果   •   Esc 隐藏",
        "Current" => "当前文件夹",
        "Hidden" => "隐藏项",
        "System" => "系统项",
        "Digest, filter or absolute path • Clear for current scope" => {
            "摘要、筛选条件或绝对路径 • 留空使用当前范围"
        }
        "Expected digest, filter or absolute path (clear for current scope) • Manifest reads beside the manifest • Export to a new .csv, .json or checksum file" => {
            "输入预期摘要、筛选条件或绝对路径（留空使用当前范围） • 按清单所在目录校验 • 可导出至新的 .csv、.json 或校验和文件"
        }
        "Calculate" => "计算",
        "Verify" => "校验",
        "Manifest" => "校验清单",
        "Export" => "导出",
        "Copy hash" => "复制哈希值",
        "Copy all" => "复制全部",
        "Copy line" => "复制行",
        "Copy path" => "复制路径",
        "Copy size" => "复制大小",
        "Find Duplicates" => "查找重复文件",
        "Disk Usage" => "磁盘占用",
        "Show folder" => "打开所在文件夹",
        "Recycle one" => "移至回收站",
        "Quick Look" => "快速查看",
        "Confirm recycle" => "确认移至回收站",
        "Replace output" => "覆盖输出文件",
        "Reading inputs…" => "正在读取输入…",
        "Partial results • active folders and recent entries" => {
            "部分结果 • 正在处理的文件夹和最近的项目"
        }
        "Keep first" => "保留第一个",
        "Keep newest" => "保留最新",
        "Keep oldest" => "保留最早",
        "Toggle" => "切换标记",
        "Clear" => "清除标记",
        "Invert" => "反选",
        "Review marked" => "检查标记项",
        "Confirm marked" => "确认回收标记项",
        "Members" => "成员数",
        "Duplicate bytes" => "重复字节数",
        "Reclaimable" => "可释放空间",
        "Match rows" => "匹配行",
        "Collapse" => "折叠",
        "Expand all" => "展开全部",
        "Allocated" => "占用空间",
        "Drill" => "进入目录",
        "Parent" => "上级目录",
        "All sizes" => "所有大小",
        "Filter" => "筛选",
        "Extensions" => "扩展名",
        "By name" => "按名称",
        "By size" => "按大小",
        "By date" => "按日期",
        "By path" => "按路径",
        "By group" => "按组",
        "Reverse" => "反向排序",
        "Choose Calculate, Find Duplicates or Disk Usage to start." => {
            "选择“计算”“查找重复文件”或“磁盘占用”开始。"
        }
        "No results in this view." => "此视图中没有结果。",
        "(no extension)" => "（无扩展名）",
        "Bytes" => "字节数",
        "Checksum" => "校验和",
        "Path" => "路径",
        "Cancelled • " => "已取消 • ",
        "allocated" => "占用空间",
        "logical" => "逻辑大小",
        "Calculating" => "计算中",
        "Matched" => "匹配",
        "Mismatched" => "不匹配",
        "Missing" => "缺失",
        "Skipped" => "已跳过",
        "View changed" => "视图已更改",
        "Unsupported native name" => "不支持此文件名",
        "Clipboard limit 8 MiB. Export instead." => "剪贴板上限为 8 MiB，请使用导出。",
        "Select a result" => "请选择一条结果",
        "Destination changed. Export again." => "目标已更改，请重新导出。",
        "Enter expected digest or absolute manifest path" => "请输入预期摘要或清单的绝对路径",
        "Unknown tool" => "未知工具",
        "This archive requires a password." => "该压缩包需要密码。",
        "Check the password or encrypted data. Try again." => "请检查密码或加密数据，然后重试。",
        "Archive or search result changed. Reopen from the folder." => {
            "压缩包或搜索结果已更改，请从文件夹重新打开。"
        }
        "Could not unlock. Check the password and archive integrity." => {
            "解锁失败，请检查密码及压缩包完整性。"
        }
        "Archive truncated or a volume is missing." => "压缩包不完整或缺少分卷。",
        "Archive" => "压缩包",
        "Reading archive directory…" => "正在读取压缩包目录…",
        "Password" => "密码",
        "Absolute path" => "绝对路径",
        "Split size in MiB · optional" => "分卷大小（MiB，可选）",
        "Enter a positive whole number of MiB, or leave Split empty." => {
            "请输入正整数作为分卷大小（MiB），或留空。"
        }
        "Choose an absolute path without '..'." => "请选择不含“..”的绝对路径。",
        "The filename extension must match the selected format." => {
            "文件扩展名必须与所选格式一致。"
        }
        "Archive changed. Reopen it before continuing." => "压缩包已更改，请重新打开后再继续。",
        "Insufficient disk space. Check completed files and free space before trying again." => {
            "磁盘空间不足，请检查已完成的文件和可用空间后重试。"
        }
        "Enter a password to encrypt filenames." => "请输入密码以加密文件名。",
        "Use up to 255 UTF-16 units without a null character." => {
            "最多 255 个 UTF-16 代码单元，不能包含空字符。"
        }
        "Password and split options require built-in 7z creation." => {
            "密码和分卷选项仅适用于内置的 7z 创建功能。"
        }
        "Configure ANOVA_RAR_EXE with a licensed Rar.exe first." => {
            "请先将 ANOVA_RAR_EXE 设置为已授权的 Rar.exe 路径。"
        }
        "Select files or folders in a loaded location first." => {
            "请先在已加载的目录中选择文件或文件夹。"
        }
        "Archive changed. Close this dialog and reload." => {
            "压缩包已更改，请关闭对话框并重新加载。"
        }
        "The selection changed. Select the entries again." => "所选项目已更改，请重新选择。",
        "Enter a password of up to 255 UTF-16 units without a null character." => {
            "密码最多 255 个 UTF-16 代码单元，不能包含空字符。"
        }
        "Filter exceeds 1024 UTF-8 bytes." => "筛选条件超过 1024 个 UTF-8 字节。",
        "Select the first volume" => "选择第一分卷",
        "Select a folder" => "选择文件夹",
        "Picker unavailable. Enter an absolute path." => "无法打开选择器，请输入绝对路径。",
        "Create an archive" => "创建压缩包",
        "Extract archive" => "解压压缩包",
        "Extract" => "解压",
        "Unlock archive" => "解锁压缩包",
        "Unlock for this view" => "在当前视图解锁",
        "Missing volume" => "缺少分卷",
        "Filter this folder" => "筛选当前文件夹",
        "Archive details" => "压缩包详情",
        "Open as archive" => "作为压缩包打开",
        "Switch to 7z" => "切换到 7z",
        "Switch to RAR" => "切换到 RAR",
        "Destination and filename" => "目标路径和文件名",
        "Folder…" => "选择文件夹…",
        "Store" => "仅存储",
        "Change level" => "更改压缩级别",
        "Solid ✓" => "固实压缩 ✓",
        "Solid" => "固实压缩",
        "Encrypt names ✓" => "加密文件名 ✓",
        "Encrypt names" => "加密文件名",
        "Optional encryption" => "加密（可选）",
        "RAR creation requires ANOVA_RAR_EXE pointing to a licensed Rar.exe." => {
            "创建 RAR 需要将 ANOVA_RAR_EXE 指向已授权的 Rar.exe。"
        }
        "Extract all entries." => "解压所有项目。",
        "Destination folder" => "目标文件夹",
        "Choose…" => "选择…",
        "Extract here" => "解压到当前位置",
        "Other pane" => "另一窗格",
        "Review conflicts in Tasks. Cancel to leave remaining files untouched." => {
            "请在任务中处理冲突。取消后不会更改剩余文件。"
        }
        "This view and its submitted jobs keep the password in memory until closed or finished." => {
            "当前视图关闭或已提交的任务完成前，密码将保留在内存中。"
        }
        "Put all parts together, then select the first volume." => {
            "请将所有分卷放在同一目录，然后选择第一分卷。"
        }
        "Select volume…" => "选择分卷…",
        "Match part of a name. Leave blank to clear." => "匹配名称的一部分，留空清除筛选。",
        "Packed size unknown" => "压缩后大小未知",
        " · Encrypted" => " · 已加密",
        " · CRC unavailable" => " · 无 CRC 信息",
        "Empty folder" => "空文件夹",
        " · Updating…" => " · 正在更新…",
        "Back" => "后退",
        "Forward" => "前进",
        "Up" => "上一级",
        "Reload" => "刷新",
        "Extract all" => "全部解压",
        "Extract selected" => "解压所选项",
        "Test archive" => "测试压缩包",
        "Properties" => "属性",
        "Create 7z" => "创建 7z",
        "Create RAR" => "创建 RAR",
        "Undo batch rename" => "撤销批量重命名",
        "Batch rename" => "批量重命名",
        "Retry copy" => "重试复制",
        "Clipboard" => "剪贴板",
        "Move" => "移动",
        "Copy selection" => "复制所选项",
        "Navigate" => "导航",
        "Roots" => "根目录",
        "Operation queue full" => "操作队列已满",
        "History unavailable | clear to reset" => "历史记录不可用 | 清空可重置",
        "Tasks | Ctrl+J" => "任务 | Ctrl+J",
        "no Everything hints" => "无 Everything 提示",
        "Everything hints" => "使用 Everything 提示",
        "unavailable" => "不可用",
        "incomplete" => "不完整",
        "Root offline or replaced" => "根目录离线或已被替换",
        "Rechecking directory changes" => "正在重新检查目录更改",
        "Changed during scan" => "扫描期间发生了更改",
        "Interrupted scan. Reconciling" => "扫描已中断，正在重新同步",
        "Local index" => "本地索引",
        "Index schema unavailable" => "索引结构不可用",
        "Index offline or starting" => "索引离线或正在启动",
        "Outside indexed folders" => "不在已索引的文件夹中",
        "Indexed folder unavailable or replaced" => "已索引的文件夹不可用或已被替换",
        "Invalid or reserved Windows name" => "名称无效或属于 Windows 保留名称",
        "Unsafe operation path" => "操作路径不安全",
        "Operation through reparse point refused" => "无法通过重解析点执行操作",
        "Protected system or profile path" => "受保护的系统或用户配置路径",
        "Links and reparse points are unsupported" => "不支持链接和重解析点",
        "Search result changed. Search again" => "搜索结果已更改，请重新搜索",
        "Item changed during operation" => "项目在操作期间发生了更改",
        "Missing name" => "缺少名称",
        "No free name" => "没有可用名称",
        "Validate result" => "验证结果",
        "Prepare" => "准备",
        "Copy to clipboard" => "复制到剪贴板",
        "Validate rename" => "验证重命名",
        "Validate open" => "验证打开操作",
        "Clipboard unavailable" => "剪贴板不可用",
        "Read clipboard" => "读取剪贴板",
        "Update clipboard after move" => "移动后更新剪贴板",
        "Destination inside source" => "目标位于源目录内",
        "Directory nesting limit" => "文件夹嵌套层级超出限制",
        "Source directory changed" => "源文件夹已更改",
        "Source replaced" => "源项目已被替换",
        "Same source and destination" => "源和目标相同",
        "Cannot replace same item or different types" => "不能替换同一项目或不同类型的项目",
        "Empty name, forbidden character or trailing space/dot" => {
            "名称为空、含有非法字符或以空格或句点结尾"
        }
        "Name exceeds 255 UTF-16 units" => "名称超过 255 个 UTF-16 代码单元",
        "Reserved Windows device name" => "Windows 保留设备名称",
        "Unexpected }" => "多余的右花括号 }",
        "Missing }" => "缺少右花括号 }",
        "Unknown template token or invalid index width" => "未知模板标记或编号宽度无效",
        "Template output exceeds limit" => "模板输出超过限制",
        "Enter search text and limit fields to 4096 bytes" => {
            "请填写查找文本，每个字段最多 4096 字节"
        }
        "Number width or separator too long" => "编号宽度或分隔符过长",
        "Rule exceeds 4096 bytes" => "规则超过 4096 字节",
        "Missing expression" => "缺少表达式",
        "Missing match" => "缺少匹配项",
        "Replacement exceeds limit" => "替换结果超过限制",
        "Number overflow" => "数字超出范围",
        "Rule output exceeds limit" => "规则输出超过限制",
        "Unsupported native filename" => "不支持此文件名",
        "Select at least one local file or folder" => "请至少选择一个本地文件或文件夹",
        "Unsupported native path" => "不支持此路径",
        "Choose siblings from one directory" => "请选择同一目录中的项目",
        "Ambiguous source names" => "无法区分源名称",
        "Path too long" => "路径过长",
        "Select regular files or directories in one physical folder" => {
            "请选择同一实体文件夹下的普通文件或目录"
        }
        "Source type changed" => "源项目类型已更改",
        "Multiple names for one object" => "同一对象有多个名称",
        "Parent changed since preview" => "预览后父文件夹已更改",
        "Destination occupied or selection changed" => "目标已被占用或所选项目已更改",
        "Source changed since preview" => "预览后源项目已更改",
        "Select an algorithm" => "请选择算法",
        "Choose one verification algorithm" => "请选择一种校验算法",
        "Use absolute manifest path" => "请使用清单的绝对路径",
        "Manifest exceeds 8 MiB" => "清单大小超过 8 MiB",
        "Changed manifest" => "清单已更改",
        "Manifest must be UTF-8" => "清单必须使用 UTF-8 编码",
        "Manifest exceeds 100,000 lines" => "清单超过 100,000 行",
        "Empty manifest" => "清单为空",
        "Invalid expected checksum" => "预期校验和无效",
        "Cancelled before metadata" => "读取元数据前已取消",
        "Cancelled before hashing" => "计算哈希值前已取消",
        "Choose a file, not a directory" => "请选择文件，不能选择目录",
        "No rows to export" => "没有可导出的行",
        "Aggregating storage" => "正在汇总磁盘占用",
        "Building storage view" => "正在生成磁盘占用视图",
        "Grouping independent files by size" => "正在按大小分组独立文件",
        "Directory" => "文件夹",
        "Task cancelled" => "任务已取消",
        "drive" => "驱动器容量",
        "used" => "已使用",
        "free" => "可用",
        "unaccounted" => "未计入",
        "allocation and unaccounted space unknown" => "占用空间和未计入空间未知",
        "Hard link" => "硬链接",
        "counted elsewhere" => "已在其他位置计入",
        "Hard link alias" => "硬链接别名",
        "excluded" => "已排除",
        "Open search directory" => "打开搜索目录",
        "Enumerate" => "枚举目录",
        "Missing modification time" => "缺少修改时间",
        "Depth limit" => "目录深度达到上限",
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_override_and_system_fallback() {
        assert!(select_language(None, true));
        assert!(!select_language(None, false));
        assert!(select_language(Some("ZH_cn"), false));
        assert!(!select_language(Some("en-US"), true));
        assert!(select_language(Some("auto"), true));
        assert!(!select_language(Some("unknown"), false));
    }

    #[test]
    fn history_retains_counts_and_handles_interruption() {
        assert_eq!(
            history_zh("Batch rename Completed | 4 OK / 0 skipped / 0 failed | 0 B | 0.15s"),
            "批量重命名 已完成 | 4 成功 / 0 跳过 / 0 失败 | 0 B | 0.15s"
        );
        assert_eq!(
            history_zh("Copy - Interrupted (outcome unknown)"),
            "复制 - 已中断（结果未知）"
        );
        assert_eq!(history_zh("unknown"), "unknown");
    }

    #[test]
    fn toolbar_and_file_types_have_translations() {
        use anova_core::EntryKind::*;
        for label in crate::commands::TOOLS
            .into_iter()
            .chain([Directory, DirectoryLink, File, Link, Other].map(|kind| kind.label()))
        {
            assert_ne!(zh_cn(label), label);
        }
        assert_eq!(zh_cn("SQLite"), "SQLite");
        assert_eq!(zh_cn("D:\\Copy"), "D:\\Copy");
    }
}

use crate::Shell;
use gpui::{AnyElement, Context, RenderImage, Window, img, prelude::*, px};
use std::{
    cell::RefCell,
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Hash, PartialEq, Eq)]
struct Key(PathBuf, i32, bool, usize);
type Cached = (Option<Arc<RenderImage>>, Option<std::sync::Weak<()>>);
pub struct Icons {
    samples: Option<async_channel::Sender<String>>,
    requests: async_channel::Sender<(Key, Option<std::sync::Weak<()>>)>,
    pending: RefCell<HashSet<Key>>,
    cache: RefCell<VecDeque<(Key, Cached)>>,
}
impl Icons {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let (requests, queue) = async_channel::bounded::<(Key, Option<std::sync::Weak<()>>)>(96);
        let (send, results) = async_channel::bounded(8);
        let _worker = std::thread::Builder::new()
            .name("anova-artwork".into())
            .spawn(move || {
                while let Ok((key, token)) = queue.recv_blocking() {
                    if send.is_closed() {
                        break;
                    }
                    let bitmap = if token.as_ref().is_some_and(|w| w.strong_count() == 0) {
                        None
                    } else {
                        anova_fs::artwork::extract(&key.0, key.1, key.2)
                            .or_else(|e| {
                                if key.2 {
                                    anova_fs::artwork::extract(&key.0, key.1, false)
                                } else {
                                    Err(e)
                                }
                            })
                            .ok()
                    };
                    if send.send_blocking((key, bitmap, token)).is_err() {
                        break;
                    }
                }
            });
        cx.spawn_in(window, async move |shell, cx| {
            while let Ok((key, bitmap, token)) = results.recv().await {
                if !matches!(
                    cx.update(|window, cx| shell.update(cx, |this, cx| {
                        let icons = &this.icons;
                        icons.pending.borrow_mut().remove(&key);
                        if token.as_ref().is_some_and(|w| w.strong_count() == 0) {
                            cx.notify();
                            return;
                        }
                        let image = bitmap
                            .and_then(|b| image::RgbaImage::from_raw(b.width, b.height, b.bgra))
                            .map(|pixels| Arc::new(RenderImage::new([image::Frame::new(pixels)])));
                        let mut cache = icons.cache.borrow_mut();
                        cache.push_front((key, (image, token)));
                        if cache.len() > 192
                            && let Some((_, (Some(old), _))) = cache.pop_back()
                        {
                            cx.drop_image(old, Some(window));
                        }
                        cx.notify();
                    })),
                    Ok(Ok(()))
                ) {
                    break;
                }
            }
        })
        .detach();
        let samples = std::env::var_os("ANOVA_RESOURCE_TRACE").and_then(|_| {
            let (tx, rx) = async_channel::bounded::<String>(4);
            std::thread::Builder::new()
                .name("anova-samples".into())
                .spawn(move || {
                    while let Ok(sample) = rx.recv_blocking() {
                        eprintln!("{sample}")
                    }
                })
                .ok()
                .map(|_| tx)
        });
        Self {
            samples,
            requests,
            pending: Default::default(),
            cache: Default::default(),
        }
    }
    pub fn sample(&self, panes: &[crate::Pane]) {
        if let Some(tx) = &self.samples {
            let counts = panes
                .iter()
                .map(|p| {
                    if p.enumerating || p.projecting {
                        None
                    } else {
                        p.source.as_ref().map(|v| v.len())
                    }
                })
                .collect::<Vec<_>>();
            let cache = self.cache.borrow();
            let bytes: usize = cache
                .iter()
                .filter_map(|(_, (image, _))| image.as_ref()?.as_bytes(0).map(<[u8]>::len))
                .sum();
            static ORIGIN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            let us = ORIGIN
                .get_or_init(std::time::Instant::now)
                .elapsed()
                .as_micros();
            let _ = tx.try_send(format!(
                "render_us={us} ready={counts:?} cache={} bitmap_bytes={bytes} pending={}",
                cache.len(),
                self.pending.borrow().len()
            ));
        }
    }
    pub fn get(
        &self,
        path: &Path,
        scale: f32,
        size: f32,
        thumb: bool,
        revision: Option<&Arc<()>>,
        fallback: &'static str,
    ) -> AnyElement {
        let key = Key(
            path.into(),
            (scale * size).ceil() as i32,
            thumb,
            revision.map_or(0, |r| Arc::as_ptr(r) as usize),
        );
        let mut cache = self.cache.borrow_mut();
        if let Some(i) = cache.iter().position(|x| x.0 == key) {
            if let Some(hit) = cache.remove(i) {
                cache.push_front(hit)
            }
            if let Some(image) = &cache[0].1.0 {
                return img(image.clone()).size(px(size)).into_any_element();
            }
        } else if !self.pending.borrow().contains(&key)
            && self
                .requests
                .try_send((key.clone(), revision.map(Arc::downgrade)))
                .is_ok()
        {
            self.pending.borrow_mut().insert(key);
        }
        fallback.into_any_element()
    }
}

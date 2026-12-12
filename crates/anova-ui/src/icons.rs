use crate::Shell;
use gpui::{AnyElement, Context, RenderImage, Window, img, prelude::*, px};
use std::{
    cell::RefCell,
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Hash, PartialEq, Eq)]
struct Key(PathBuf, i32, bool, u64);
type Cached = Option<Arc<RenderImage>>;
pub struct Icons {
    requests: async_channel::Sender<Key>,
    pending: RefCell<HashSet<Key>>,
    cache: RefCell<VecDeque<(Key, Cached)>>,
}
impl Icons {
    pub fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let (requests, queue) = async_channel::bounded::<Key>(96);
        let (send, results) = async_channel::bounded(8);
        let _worker = std::thread::Builder::new()
            .name("anova-artwork".into())
            .spawn(move || {
                while let Ok(key) = queue.recv_blocking() {
                    if send.is_closed() {
                        break;
                    }
                    let bitmap = anova_fs::artwork::extract(&key.0, key.1, key.2).ok();
                    if send.send_blocking((key, bitmap)).is_err() {
                        break;
                    }
                }
            });
        cx.spawn_in(window, async move |shell, cx| {
            while let Ok((key, bitmap)) = results.recv().await {
                if !matches!(
                    cx.update(|window, cx| shell.update(cx, |this, cx| {
                        let icons = &this.icons;
                        icons.pending.borrow_mut().remove(&key);
                        let image = bitmap
                            .and_then(|b| image::RgbaImage::from_raw(b.width, b.height, b.bgra))
                            .map(|pixels| Arc::new(RenderImage::new([image::Frame::new(pixels)])));
                        let mut cache = icons.cache.borrow_mut();
                        cache.push_front((key, image));
                        if cache.len() > 192
                            && let Some((_, Some(old))) = cache.pop_back()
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
        Self {
            requests,
            pending: Default::default(),
            cache: Default::default(),
        }
    }
    pub fn get(
        &self,
        path: &Path,
        scale: f32,
        size: f32,
        thumb: bool,
        revision: u64,
        fallback: &'static str,
    ) -> AnyElement {
        let key = Key(path.into(), (scale * size).ceil() as i32, thumb, revision);
        let mut cache = self.cache.borrow_mut();
        if let Some(i) = cache.iter().position(|x| x.0 == key) {
            if let Some(hit) = cache.remove(i) {
                cache.push_front(hit)
            }
            if let Some(image) = &cache[0].1 {
                return img(image.clone()).size(px(size)).into_any_element();
            }
        } else if !self.pending.borrow().contains(&key)
            && self.requests.try_send(key.clone()).is_ok()
        {
            self.pending.borrow_mut().insert(key);
        }
        fallback.into_any_element()
    }
}

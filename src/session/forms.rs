//! What only the settings ask of the session.

use gpui_kit::Context;
use symphh_engine::sources;

use super::Session;

impl Session {
    /// How many megabytes the songs kept from servers may take, or `None` to
    /// keep none. What is too much goes at once, but not the song that plays,
    /// and what is left is counted.
    pub fn keep_songs(&mut self, most: Option<u32>, cx: &mut Context<Self>) {
        self.change_settings(
            |settings| {
                settings.song_cache = most.is_some();
                if let Some(most) = most {
                    settings.song_cache_mb = most.clamp(sources::SONG_CACHE_MB.0, sources::SONG_CACHE_MB.1);
                }
            },
            cx,
        );
        self.shrink_cache(if self.settings.song_cache { self.settings.song_cache_mb } else { 0 }, cx);
    }

    /// Let go of the songs kept from servers, but not of those in use.
    pub fn empty_cache(&mut self, cx: &mut Context<Self>) {
        self.shrink_cache(0, cx);
    }

    fn shrink_cache(&mut self, limit: u32, cx: &mut Context<Self>) {
        let keep = self.songs_in_use();
        let task = cx.background_executor().spawn(async move {
            sources::shrink_song_cache(limit, &keep);
            sources::song_cache_used()
        });
        cx.spawn(async move |this, cx| {
            let used = task.await;
            this.update(cx, |this, cx| {
                this.cache_used = Some(used);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

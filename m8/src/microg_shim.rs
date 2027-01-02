// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room GMS API compatibility shim (maps tile URLs, location cache, FCM queue, OAuth store).
//!
//! Safety note: clean-room compatibility APIs only — NO Play Integrity spoofing and NO anti-cheat bypass.

use std::collections::{HashMap, VecDeque};

#[derive(Debug, Default)]
pub struct MicroGShimState {
    last_location: Option<(f64, f64, f32)>,
    fcm_tokens: HashMap<String, String>,
    fcm_queue: VecDeque<(String, String)>,
    oauth_tokens: HashMap<(String, String), String>,
    next_token_id: u64,
}

impl MicroGShimState {
    pub fn new() -> Self {
        Self {
            last_location: None,
            fcm_tokens: HashMap::new(),
            fcm_queue: VecDeque::new(),
            oauth_tokens: HashMap::new(),
            next_token_id: 1,
        }
    }

    pub fn maps_tile_url(z: u32, x: u32, y: u32) -> String {
        format!("https://tile.openstreetmap.org/{z}/{x}/{y}.png")
    }

    pub fn set_last_location(&mut self, lat: f64, lon: f64, accuracy_m: f32) {
        self.last_location = Some((lat, lon, accuracy_m));
    }

    pub fn get_last_location(&self) -> Option<(f64, f64, f32)> {
        self.last_location
    }

    pub fn fcm_register(&mut self, sender_id: &str) -> String {
        if let Some(existing) = self.fcm_tokens.get(sender_id) {
            return existing.clone();
        }
        let id = self.next_token_id.max(1);
        self.next_token_id = id + 1;
        let token = format!("microg-fcm-{sender_id}-{id:08x}");
        self.fcm_tokens.insert(sender_id.to_string(), token.clone());
        token
    }

    pub fn fcm_deliver(&mut self, title: &str, body: &str) {
        self.fcm_queue
            .push_back((title.to_string(), body.to_string()));
    }

    pub fn fcm_poll(&mut self) -> Option<(String, String)> {
        self.fcm_queue.pop_front()
    }

    pub fn oauth_store_token(&mut self, account: &str, scope: &str, token: &str) {
        self.oauth_tokens
            .insert((account.to_string(), scope.to_string()), token.to_string());
    }

    pub fn oauth_get_token(&self, account: &str, scope: &str) -> Option<&str> {
        self.oauth_tokens
            .get(&(account.to_string(), scope.to_string()))
            .map(String::as_str)
    }
}

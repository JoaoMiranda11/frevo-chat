use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::sync::{mpsc, oneshot, watch};

use crate::astar::{find_path, Point};

pub const MAX_GALERA: usize = 7;
pub const DEFAULT_WIDTH: i32 = 12;
pub const DEFAULT_HEIGHT: i32 = 12;
pub const DEFAULT_TICK: Duration = Duration::from_millis(50);
const STEP_EVERY_TICKS: u64 = 4;
const MAX_CHAT_CHARS: usize = 280;

#[derive(Debug, Clone, Serialize)]
pub struct Avatar {
    pub user_id: String,
    pub handle: String,
    pub display_name: String,
    pub avatar_url: String,
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Snapshot {
        house_handle: String,
        width: i32,
        height: i32,
        max_galera: usize,
        avatars: Vec<Avatar>,
    },
    AvatarJoined {
        avatar: Avatar,
    },
    AvatarLeft {
        user_id: String,
    },
    AvatarMoved {
        user_id: String,
        x: i32,
        y: i32,
    },
    Chat {
        user_id: String,
        handle: String,
        text: String,
        sent_at_unix_ms: i64,
    },
    Error {
        code: String,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinError {
    Full,
    Closed,
}

impl std::fmt::Display for JoinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JoinError::Full => write!(f, "casa lotada (limite de 7 pessoas)"),
            JoinError::Closed => write!(f, "casa encerrada"),
        }
    }
}

struct Member {
    avatar: Avatar,
    path: Vec<Point>,
    send: mpsc::Sender<Event>,
    generation: u64,
}

enum Command {
    Join {
        avatar: Avatar,
        send: mpsc::Sender<Event>,
        reply: oneshot::Sender<Result<u64, JoinError>>,
    },
    Leave {
        user_id: String,
        generation: u64,
        done: oneshot::Sender<()>,
    },
    Move {
        user_id: String,
        target: Point,
    },
    Chat {
        user_id: String,
        text: String,
    },
}

#[derive(Clone)]
pub struct House {
    cmds: mpsc::Sender<Command>,
    stop: watch::Sender<bool>,
}

impl House {
    pub fn spawn(
        handle: String,
        tick: Duration,
        on_empty: impl Fn(String) + Send + Sync + 'static,
    ) -> Self {
        let tick = if tick.is_zero() { DEFAULT_TICK } else { tick };
        let (cmds_tx, cmds_rx) = mpsc::channel(64);
        let (stop_tx, stop_rx) = watch::channel(false);
        let actor = Actor {
            handle,
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            blocked: HashSet::new(),
            members: HashMap::new(),
            tick_count: 0,
            on_empty: Box::new(on_empty),
        };
        tokio::spawn(actor.run(cmds_rx, stop_rx, tick));
        Self {
            cmds: cmds_tx,
            stop: stop_tx,
        }
    }

    pub async fn join(&self, avatar: Avatar, send: mpsc::Sender<Event>) -> Result<u64, JoinError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.cmds
            .send(Command::Join {
                avatar,
                send,
                reply: reply_tx,
            })
            .await
            .map_err(|_| JoinError::Closed)?;
        reply_rx.await.unwrap_or(Err(JoinError::Closed))
    }

    pub async fn leave(&self, user_id: &str, generation: u64) {
        let (done_tx, done_rx) = oneshot::channel();
        if self
            .cmds
            .send(Command::Leave {
                user_id: user_id.to_string(),
                generation,
                done: done_tx,
            })
            .await
            .is_err()
        {
            return;
        }
        let _ = done_rx.await;
    }

    pub async fn move_to(&self, user_id: &str, target: Point) {
        let _ = self
            .cmds
            .send(Command::Move {
                user_id: user_id.to_string(),
                target,
            })
            .await;
    }

    pub async fn chat(&self, user_id: &str, text: &str) {
        let _ = self
            .cmds
            .send(Command::Chat {
                user_id: user_id.to_string(),
                text: text.to_string(),
            })
            .await;
    }

    pub fn stop(&self) {
        let _ = self.stop.send(true);
    }
}

struct Actor {
    handle: String,
    width: i32,
    height: i32,
    blocked: HashSet<Point>,
    members: HashMap<String, Member>,
    tick_count: u64,
    on_empty: Box<dyn Fn(String) + Send + Sync>,
}

impl Actor {
    async fn run(
        mut self,
        mut cmds: mpsc::Receiver<Command>,
        mut stop: watch::Receiver<bool>,
        tick: Duration,
    ) {
        let mut ticker = tokio::time::interval(tick);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;

        loop {
            tokio::select! {
                biased;
                changed = stop.changed() => {
                    if changed.is_err() || *stop.borrow() {
                        break;
                    }
                }
                cmd = cmds.recv() => {
                    match cmd {
                        Some(Command::Join { avatar, send, reply }) => {
                            let result = self.handle_join(avatar, send);
                            let _ = reply.send(result);
                        }
                        Some(Command::Leave { user_id, generation, done }) => {
                            self.handle_leave(&user_id, generation);
                            let _ = done.send(());
                        }
                        Some(Command::Move { user_id, target }) => self.handle_move(&user_id, target),
                        Some(Command::Chat { user_id, text }) => self.handle_chat(&user_id, &text),
                        None => break,
                    }
                }
                _ = ticker.tick() => self.tick(),
            }
        }
    }

    fn handle_join(
        &mut self,
        mut avatar: Avatar,
        send: mpsc::Sender<Event>,
    ) -> Result<u64, JoinError> {
        if let Some(existing) = self.members.get_mut(&avatar.user_id) {
            existing.generation += 1;
            existing.send = send.clone();
            existing.avatar.handle = avatar.handle;
            existing.avatar.display_name = avatar.display_name;
            existing.avatar.avatar_url = avatar.avatar_url;
            let generation = existing.generation;
            self.send_snapshot(&send);
            return Ok(generation);
        }
        if self.members.len() >= MAX_GALERA {
            return Err(JoinError::Full);
        }

        let spawn = self.pick_spawn();
        avatar.x = spawn.x;
        avatar.y = spawn.y;
        let generation = 1;
        let member = Member {
            avatar: avatar.clone(),
            path: Vec::new(),
            send: send.clone(),
            generation,
        };
        let user_id = avatar.user_id.clone();
        self.members.insert(user_id.clone(), member);
        self.send_snapshot(&send);
        self.broadcast_except(&user_id, Event::AvatarJoined { avatar });
        Ok(generation)
    }

    fn handle_leave(&mut self, user_id: &str, generation: u64) {
        let Some(member) = self.members.get(user_id) else {
            return;
        };
        if member.generation != generation {
            return;
        }
        self.members.remove(user_id);
        self.broadcast(Event::AvatarLeft {
            user_id: user_id.to_string(),
        });
        if self.members.is_empty() {
            (self.on_empty)(self.handle.clone());
        }
    }

    fn handle_move(&mut self, user_id: &str, target: Point) {
        let Some(member) = self.members.get_mut(user_id) else {
            return;
        };
        let start = Point {
            x: member.avatar.x,
            y: member.avatar.y,
        };
        member.path = find_path(self.width, self.height, &self.blocked, start, target);
    }

    fn handle_chat(&mut self, user_id: &str, text: &str) {
        let Some(member) = self.members.get(user_id) else {
            return;
        };
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let text = truncate_chars(text, MAX_CHAT_CHARS).to_string();
        self.broadcast(Event::Chat {
            user_id: member.avatar.user_id.clone(),
            handle: member.avatar.handle.clone(),
            text,
            sent_at_unix_ms: unix_millis(),
        });
    }

    fn tick(&mut self) {
        self.tick_count += 1;
        if self.tick_count % STEP_EVERY_TICKS != 0 {
            return;
        }
        let steps: Vec<(String, i32, i32)> = self
            .members
            .iter_mut()
            .filter_map(|(id, member)| {
                if member.path.is_empty() {
                    return None;
                }
                let next = member.path.remove(0);
                member.avatar.x = next.x;
                member.avatar.y = next.y;
                Some((id.clone(), next.x, next.y))
            })
            .collect();
        for (user_id, x, y) in steps {
            self.broadcast(Event::AvatarMoved { user_id, x, y });
        }
    }

    fn pick_spawn(&self) -> Point {
        let occupied: HashSet<Point> = self
            .members
            .values()
            .map(|m| Point {
                x: m.avatar.x,
                y: m.avatar.y,
            })
            .collect();
        let cx = self.width / 2;
        let cy = self.height / 2;
        for r in 0..self.width {
            for dx in -r..=r {
                for dy in -r..=r {
                    let p = Point {
                        x: cx + dx,
                        y: cy + dy,
                    };
                    if p.x >= 0
                        && p.x < self.width
                        && p.y >= 0
                        && p.y < self.height
                        && !self.blocked.contains(&p)
                        && !occupied.contains(&p)
                    {
                        return p;
                    }
                }
            }
        }
        Point { x: 0, y: 0 }
    }

    fn send_snapshot(&self, send: &mpsc::Sender<Event>) {
        let avatars = self.members.values().map(|m| m.avatar.clone()).collect();
        let _ = send.try_send(Event::Snapshot {
            house_handle: self.handle.clone(),
            width: self.width,
            height: self.height,
            max_galera: MAX_GALERA,
            avatars,
        });
    }

    fn broadcast(&self, ev: Event) {
        for member in self.members.values() {
            let _ = member.send.try_send(ev.clone());
        }
    }

    fn broadcast_except(&self, skip: &str, ev: Event) {
        for (id, member) in &self.members {
            if id == skip {
                continue;
            }
            let _ = member.send.try_send(ev.clone());
        }
    }
}

fn truncate_chars(s: &str, max: usize) -> &str {
    if s.chars().count() <= max {
        return s;
    }
    match s.char_indices().nth(max) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

fn unix_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub struct Manager {
    houses: Mutex<HashMap<String, House>>,
}

impl Manager {
    pub fn new() -> Self {
        Self {
            houses: Mutex::new(HashMap::new()),
        }
    }

    pub fn get_or_create(self: &Arc<Self>, handle: &str) -> House {
        let handle = handle.trim().to_lowercase();
        let mut guard = self.houses.lock().expect("mapa de casas");
        if let Some(house) = guard.get(&handle) {
            return house.clone();
        }
        let mgr = Arc::clone(self);
        let house = House::spawn(handle.clone(), DEFAULT_TICK, move |empty| {
            mgr.remove(&empty)
        });
        guard.insert(handle, house.clone());
        house
    }

    fn remove(&self, handle: &str) {
        if let Some(house) = self.houses.lock().expect("mapa de casas").remove(handle) {
            house.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejects_the_eighth_person() {
        let house = House::spawn("joao".into(), Duration::from_millis(10), |_| {});
        for i in 0..MAX_GALERA {
            let (tx, _rx) = mpsc::channel(8);
            house
                .join(
                    Avatar {
                        user_id: format!("u-{i}"),
                        handle: format!("user{i}"),
                        display_name: String::new(),
                        avatar_url: String::new(),
                        x: 0,
                        y: 0,
                    },
                    tx,
                )
                .await
                .unwrap();
        }
        let (tx, _rx) = mpsc::channel(8);
        let err = house
            .join(
                Avatar {
                    user_id: "u-extra".into(),
                    handle: "extra".into(),
                    display_name: String::new(),
                    avatar_url: String::new(),
                    x: 0,
                    y: 0,
                },
                tx,
            )
            .await
            .unwrap_err();
        assert_eq!(err, JoinError::Full);
        house.stop();
    }

    #[tokio::test]
    async fn moves_and_chats_without_storing_chat() {
        let house = House::spawn("joao".into(), Duration::from_millis(5), |_| {});
        let (tx, mut rx) = mpsc::channel(32);
        house
            .join(
                Avatar {
                    user_id: "u-1".into(),
                    handle: "joao".into(),
                    display_name: "João".into(),
                    avatar_url: String::new(),
                    x: 0,
                    y: 0,
                },
                tx,
            )
            .await
            .unwrap();

        let snap = rx.recv().await.unwrap();
        let Event::Snapshot { avatars, .. } = snap else {
            panic!("snapshot inesperado");
        };
        assert_eq!(avatars.len(), 1);
        let target = Point {
            x: avatars[0].x + 1,
            y: avatars[0].y,
        };
        house.move_to("u-1", target).await;

        let moved = tokio::time::timeout(Duration::from_millis(500), async {
            loop {
                match rx.recv().await {
                    Some(Event::AvatarMoved { x, y, .. }) if x == target.x && y == target.y => {
                        return true
                    }
                    Some(_) => continue,
                    None => return false,
                }
            }
        })
        .await;
        assert_eq!(moved, Ok(true), "timeout esperando avatar_moved");

        house.chat("u-1", "fala galera!").await;
        let chat = tokio::time::timeout(Duration::from_millis(500), rx.recv()).await;
        match chat {
            Ok(Some(Event::Chat { text, .. })) => assert_eq!(text, "fala galera!"),
            other => panic!("evento de chat inesperado: {other:?}"),
        }
        house.stop();
    }

    fn person(id: &str, handle: &str) -> Avatar {
        Avatar {
            user_id: id.into(),
            handle: handle.into(),
            display_name: handle.into(),
            avatar_url: String::new(),
            x: 0,
            y: 0,
        }
    }

    async fn take<F>(rx: &mut mpsc::Receiver<Event>, pred: F) -> Event
    where
        F: Fn(&Event) -> bool,
    {
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                let ev = rx.recv().await.expect("canal da casa fechou");
                if pred(&ev) {
                    return ev;
                }
            }
        })
        .await
        .expect("timeout esperando evento da casa")
    }

    #[tokio::test]
    async fn two_people_share_the_house_and_rejoin_is_one_slot() {
        let house = House::spawn("ana".into(), Duration::from_millis(10), |_| {});
        let (tx_a, mut rx_a) = mpsc::channel(64);
        let gen_a = house.join(person("a", "ana"), tx_a).await.unwrap();
        let Event::Snapshot { avatars, .. } =
            take(&mut rx_a, |ev| matches!(ev, Event::Snapshot { .. })).await
        else {
            panic!("snapshot da ana");
        };
        assert_eq!(avatars.len(), 1);

        let (tx_b, mut rx_b) = mpsc::channel(64);
        let gen_b = house.join(person("b", "bia"), tx_b).await.unwrap();
        let Event::Snapshot { avatars, .. } =
            take(&mut rx_b, |ev| matches!(ev, Event::Snapshot { .. })).await
        else {
            panic!("snapshot da bia");
        };
        assert_eq!(avatars.len(), 2);
        assert!(avatars.iter().any(|avatar| avatar.user_id == "a"));
        assert!(avatars.iter().any(|avatar| avatar.user_id == "b"));

        let Event::AvatarJoined { avatar } =
            take(&mut rx_a, |ev| matches!(ev, Event::AvatarJoined { .. })).await
        else {
            panic!("ana deveria ver a bia entrar");
        };
        assert_eq!(avatar.user_id, "b");

        let (tx_b2, mut rx_b2) = mpsc::channel(64);
        let gen_b2 = house.join(person("b", "bia"), tx_b2).await.unwrap();
        assert!(gen_b2 > gen_b);
        let Event::Snapshot { avatars, .. } =
            take(&mut rx_b2, |ev| matches!(ev, Event::Snapshot { .. })).await
        else {
            panic!("snapshot da bia ao reconectar");
        };
        assert_eq!(avatars.len(), 2, "reconectar não pode ocupar duas vagas");
        assert_eq!(
            avatars
                .iter()
                .filter(|avatar| avatar.user_id == "b")
                .count(),
            1
        );

        house.leave("b", gen_b).await;
        while let Ok(ev) = rx_a.try_recv() {
            if let Event::AvatarLeft { user_id } = ev {
                assert_ne!(user_id, "b", "leave antigo derrubou a sessão nova");
            }
        }

        house.leave("b", gen_b2).await;
        let Event::AvatarLeft { user_id } =
            take(&mut rx_a, |ev| matches!(ev, Event::AvatarLeft { .. })).await
        else {
            panic!("ana deveria ver a bia sair");
        };
        assert_eq!(user_id, "b");

        let (tx_c, mut rx_c) = mpsc::channel(8);
        let gen_c = house.join(person("c", "caio"), tx_c).await.unwrap();
        let Event::Snapshot { avatars, .. } =
            take(&mut rx_c, |ev| matches!(ev, Event::Snapshot { .. })).await
        else {
            panic!("snapshot do caio");
        };
        assert!(avatars.iter().any(|avatar| avatar.user_id == "a"));
        assert!(!avatars.iter().any(|avatar| avatar.user_id == "b"));
        house.leave("c", gen_c).await;

        for i in 0..6 {
            let (tx, _rx) = mpsc::channel(4);
            house
                .join(person(&format!("d{i}"), &format!("d{i}")), tx)
                .await
                .unwrap();
        }
        let (tx_extra, _rx_extra) = mpsc::channel(4);
        let err = house
            .join(person("extra", "extra"), tx_extra)
            .await
            .unwrap_err();
        assert_eq!(err, JoinError::Full);

        house.leave("a", gen_a).await;
        let (tx_extra, _rx_extra) = mpsc::channel(4);
        house
            .join(person("extra", "extra"), tx_extra)
            .await
            .unwrap();
        house.stop();
    }
}

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use frevo_auth::normalize_house_handle;
use serde::Serialize;
use tokio::runtime::Handle;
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
    pub is_owner: bool,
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
    session_id: u64,
    replaced: oneshot::Sender<()>,
}

enum Command {
    Join {
        avatar: Avatar,
        send: mpsc::Sender<Event>,
        reply: oneshot::Sender<Result<Session, JoinError>>,
    },
    Leave {
        user_id: String,
        session_id: u64,
        done: Option<oneshot::Sender<()>>,
    },
    Move {
        user_id: String,
        session_id: u64,
        target: Point,
    },
    Chat {
        user_id: String,
        session_id: u64,
        text: String,
    },
}

#[derive(Debug)]
pub struct Session {
    id: u64,
    replaced: oneshot::Receiver<()>,
    replacement: Option<bool>,
    user_id: String,
    cmds: Option<mpsc::WeakSender<Command>>,
    runtime: Handle,
}

impl Session {
    pub fn id(&self) -> u64 {
        self.id
    }

    pub async fn wait_for_replacement(&mut self) -> bool {
        if let Some(replaced) = self.replacement {
            return replaced;
        }
        let replaced = (&mut self.replaced).await.is_ok();
        self.replacement = Some(replaced);
        replaced
    }

    pub fn was_replaced(&mut self) -> bool {
        if let Some(replaced) = self.replacement {
            return replaced;
        }
        let replaced = match self.replaced.try_recv() {
            Ok(()) => true,
            Err(oneshot::error::TryRecvError::Closed) => false,
            Err(oneshot::error::TryRecvError::Empty) => return false,
        };
        self.replacement = Some(replaced);
        replaced
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.was_replaced() {
            return;
        }
        let Some(cmds) = self.cmds.as_ref().and_then(mpsc::WeakSender::upgrade) else {
            return;
        };
        let leave = Command::Leave {
            user_id: std::mem::take(&mut self.user_id),
            session_id: self.id,
            done: None,
        };
        if let Err(mpsc::error::TrySendError::Full(leave)) = cmds.try_send(leave) {
            self.runtime.spawn(async move {
                let _ = cmds.send(leave).await;
            });
        }
    }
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
        on_exit: impl Fn(String) + Send + Sync + 'static,
    ) -> Self {
        let tick = if tick.is_zero() { DEFAULT_TICK } else { tick };
        let (cmds_tx, cmds_rx) = mpsc::channel(64);
        let (stop_tx, stop_rx) = watch::channel(false);
        let runtime = Handle::current();
        let actor = Actor {
            handle,
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            blocked: HashSet::new(),
            members: HashMap::new(),
            cmds: cmds_tx.downgrade(),
            runtime: runtime.clone(),
            last_session_id: 0,
            tick_count: 0,
            on_exit: Box::new(on_exit),
        };
        runtime.spawn(actor.run(cmds_rx, stop_rx, tick));
        Self {
            cmds: cmds_tx,
            stop: stop_tx,
        }
    }

    pub async fn join(
        &self,
        avatar: Avatar,
        send: mpsc::Sender<Event>,
    ) -> Result<Session, JoinError> {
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

    pub async fn leave(&self, user_id: &str, session_id: u64) {
        let (done_tx, done_rx) = oneshot::channel();
        if self
            .cmds
            .send(Command::Leave {
                user_id: user_id.to_string(),
                session_id,
                done: Some(done_tx),
            })
            .await
            .is_err()
        {
            return;
        }
        let _ = done_rx.await;
    }

    pub async fn move_to(&self, user_id: &str, session_id: u64, target: Point) {
        let _ = self
            .cmds
            .send(Command::Move {
                user_id: user_id.to_string(),
                session_id,
                target,
            })
            .await;
    }

    pub async fn chat(&self, user_id: &str, session_id: u64, text: &str) {
        let _ = self
            .cmds
            .send(Command::Chat {
                user_id: user_id.to_string(),
                session_id,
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
    cmds: mpsc::WeakSender<Command>,
    runtime: Handle,
    last_session_id: u64,
    tick_count: u64,
    on_exit: Box<dyn Fn(String) + Send + Sync>,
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
                _ = ticker.tick(), if !self.members.is_empty() => self.tick(),
                cmd = cmds.recv() => {
                    match cmd {
                        Some(Command::Join { avatar, send, reply }) => {
                            self.handle_join(avatar, send, reply);
                        }
                        Some(Command::Leave { user_id, session_id, done }) => {
                            self.handle_leave(&user_id, session_id);
                            if let Some(done) = done {
                                let _ = done.send(());
                            }
                        }
                        Some(Command::Move { user_id, session_id, target }) => {
                            self.handle_move(&user_id, session_id, target);
                        }
                        Some(Command::Chat { user_id, session_id, text }) => {
                            self.handle_chat(&user_id, session_id, &text);
                        }
                        None => break,
                    }
                }
            }
            if self.members.is_empty() {
                break;
            }
        }
        // O gerente retira esta casa do mapa antes de fechar a fila de comandos.
        (self.on_exit)(self.handle);
    }

    fn handle_join(
        &mut self,
        mut avatar: Avatar,
        send: mpsc::Sender<Event>,
        reply: oneshot::Sender<Result<Session, JoinError>>,
    ) {
        if reply.is_closed() {
            return;
        }
        if !self.members.contains_key(&avatar.user_id) && self.members.len() >= MAX_GALERA {
            let _ = reply.send(Err(JoinError::Full));
            return;
        }
        self.last_session_id = self
            .last_session_id
            .checked_add(1)
            .expect("identificadores de sessão esgotados");
        let session_id = self.last_session_id;
        let (replaced, notification) = oneshot::channel();
        let session = Session {
            id: session_id,
            replaced: notification,
            replacement: None,
            user_id: avatar.user_id.clone(),
            cmds: Some(self.cmds.clone()),
            runtime: self.runtime.clone(),
        };
        // Se a resposta for descartada após o envio, Session devolve a vaga ao cair.
        if let Err(Ok(mut session)) = reply.send(Ok(session)) {
            session.cmds = None;
            return;
        }

        if let Some(existing) = self.members.get_mut(&avatar.user_id) {
            let previous = std::mem::replace(&mut existing.replaced, replaced);
            existing.session_id = session_id;
            let _ = previous.send(());
            existing.send = send.clone();
            avatar.x = existing.avatar.x;
            avatar.y = existing.avatar.y;
            existing.avatar = avatar;
            self.send_snapshot(&send);
            return;
        }

        let spawn = self.pick_spawn();
        avatar.x = spawn.x;
        avatar.y = spawn.y;
        let member = Member {
            avatar: avatar.clone(),
            path: Vec::new(),
            send: send.clone(),
            session_id,
            replaced,
        };
        let user_id = avatar.user_id.clone();
        self.members.insert(user_id.clone(), member);
        self.send_snapshot(&send);
        self.broadcast_except(&user_id, Event::AvatarJoined { avatar });
    }

    fn handle_leave(&mut self, user_id: &str, session_id: u64) {
        if !self
            .members
            .get(user_id)
            .is_some_and(|member| member.session_id == session_id)
        {
            return;
        }
        self.members.remove(user_id);
        self.broadcast(Event::AvatarLeft {
            user_id: user_id.to_string(),
        });
    }

    fn handle_move(&mut self, user_id: &str, session_id: u64, target: Point) {
        let Some(member) = self
            .members
            .get_mut(user_id)
            .filter(|member| member.session_id == session_id)
        else {
            return;
        };
        let start = Point {
            x: member.avatar.x,
            y: member.avatar.y,
        };
        member.path = find_path(self.width, self.height, &self.blocked, start, target);
    }

    fn handle_chat(&mut self, user_id: &str, session_id: u64, text: &str) {
        let Some(member) = self
            .members
            .get(user_id)
            .filter(|member| member.session_id == session_id)
        else {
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

    pub async fn join(
        self: &Arc<Self>,
        handle: &str,
        avatar: Avatar,
        send: mpsc::Sender<Event>,
    ) -> Result<(House, Session), JoinError> {
        let handle = normalize_house_handle(handle);
        loop {
            let house = self.get_or_create(&handle);
            match house.join(avatar.clone(), send.clone()).await {
                Ok(session) => return Ok((house, session)),
                Err(JoinError::Closed) => continue,
                Err(JoinError::Full) => return Err(JoinError::Full),
            }
        }
    }

    fn get_or_create(self: &Arc<Self>, handle: &str) -> House {
        let mut guard = self.houses.lock().expect("mapa de casas");
        if let Some(house) = guard.get(handle).filter(|house| !house.cmds.is_closed()) {
            return house.clone();
        }
        let manager = Arc::downgrade(self);
        let house = House::spawn(handle.to_owned(), DEFAULT_TICK, move |handle| {
            if let Some(manager) = manager.upgrade() {
                manager
                    .houses
                    .lock()
                    .expect("mapa de casas")
                    .remove(&handle);
            }
        });
        guard.insert(handle.to_owned(), house.clone());
        house
    }
}

impl Default for Manager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejects_the_eighth_person() {
        let house = House::spawn("joao".into(), Duration::from_millis(10), |_| {});
        let mut sessions = Vec::new();
        for i in 0..MAX_GALERA {
            let (tx, _rx) = mpsc::channel(8);
            let session = house
                .join(person(&format!("u-{i}"), &format!("user{i}")), tx)
                .await
                .unwrap();
            sessions.push(session);
        }
        let (tx, _rx) = mpsc::channel(8);
        let err = house
            .join(person("u-extra", "extra"), tx)
            .await
            .unwrap_err();
        assert_eq!(err, JoinError::Full);
        house.stop();
    }

    #[tokio::test]
    async fn moves_and_chats_without_storing_chat() {
        let house = House::spawn("joao".into(), Duration::from_millis(5), |_| {});
        let (tx, mut rx) = mpsc::channel(32);
        let session = house.join(person("u-1", "joao"), tx).await.unwrap();

        let snap = rx.recv().await.unwrap();
        let Event::Snapshot { avatars, .. } = snap else {
            panic!("snapshot inesperado");
        };
        assert_eq!(avatars.len(), 1);
        let target = Point {
            x: avatars[0].x + 1,
            y: avatars[0].y,
        };
        house.move_to("u-1", session.id, target).await;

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

        house.chat("u-1", session.id, "fala galera!").await;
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
            is_owner: false,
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
        let session_a = house.join(person("a", "ana"), tx_a).await.unwrap();
        let Event::Snapshot { avatars, .. } =
            take(&mut rx_a, |ev| matches!(ev, Event::Snapshot { .. })).await
        else {
            panic!("snapshot da ana");
        };
        assert_eq!(avatars.len(), 1);

        let (tx_b, mut rx_b) = mpsc::channel(64);
        let session_b = house.join(person("b", "bia"), tx_b).await.unwrap();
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
        let session_b2 = house.join(person("b", "bia"), tx_b2).await.unwrap();
        assert!(session_b2.id > session_b.id);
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

        house.leave("b", session_b.id).await;
        while let Ok(ev) = rx_a.try_recv() {
            if let Event::AvatarLeft { user_id } = ev {
                assert_ne!(user_id, "b", "leave antigo derrubou a sessão nova");
            }
        }

        house.leave("b", session_b2.id).await;
        let Event::AvatarLeft { user_id } =
            take(&mut rx_a, |ev| matches!(ev, Event::AvatarLeft { .. })).await
        else {
            panic!("ana deveria ver a bia sair");
        };
        assert_eq!(user_id, "b");

        let (tx_c, mut rx_c) = mpsc::channel(8);
        let session_c = house.join(person("c", "caio"), tx_c).await.unwrap();
        let Event::Snapshot { avatars, .. } =
            take(&mut rx_c, |ev| matches!(ev, Event::Snapshot { .. })).await
        else {
            panic!("snapshot do caio");
        };
        assert!(avatars.iter().any(|avatar| avatar.user_id == "a"));
        assert!(!avatars.iter().any(|avatar| avatar.user_id == "b"));
        house.leave("c", session_c.id).await;

        let mut sessions = Vec::new();
        for i in 0..6 {
            let (tx, _rx) = mpsc::channel(4);
            let session = house
                .join(person(&format!("d{i}"), &format!("d{i}")), tx)
                .await
                .unwrap();
            sessions.push(session);
        }
        let (tx_extra, _rx_extra) = mpsc::channel(4);
        let err = house
            .join(person("extra", "extra"), tx_extra)
            .await
            .unwrap_err();
        assert_eq!(err, JoinError::Full);

        house.leave("a", session_a.id).await;
        let (tx_extra, _rx_extra) = mpsc::channel(4);
        let _extra = house
            .join(person("extra", "extra"), tx_extra)
            .await
            .unwrap();
        house.stop();
    }

    async fn snapshot(rx: &mut mpsc::Receiver<Event>) -> Vec<Avatar> {
        let Event::Snapshot { avatars, .. } =
            take(rx, |ev| matches!(ev, Event::Snapshot { .. })).await
        else {
            unreachable!()
        };
        avatars
    }

    #[tokio::test]
    async fn replaced_session_cannot_move_chat_or_leave_even_after_returning() {
        let house = House::spawn("ana".into(), Duration::from_millis(5), |_| {});
        let (tx_a, mut rx_a) = mpsc::channel(16);
        let observer = house.join(person("a", "ana"), tx_a).await.unwrap();
        let observer_position = snapshot(&mut rx_a).await.remove(0);
        let (tx_old, _rx_old) = mpsc::channel(8);
        let mut old = house.join(person("b", "bia"), tx_old).await.unwrap();
        let (tx_current, mut rx_current) = mpsc::channel(16);
        let current = house.join(person("b", "bia"), tx_current).await.unwrap();
        let original = snapshot(&mut rx_current)
            .await
            .into_iter()
            .find(|a| a.user_id == "b")
            .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_secs(1), old.wait_for_replacement())
                .await
                .unwrap()
        );
        assert!(old.was_replaced());

        house
            .move_to(
                "b",
                old.id,
                Point {
                    x: original.x + 1,
                    y: original.y,
                },
            )
            .await;
        house.chat("b", old.id, "aba anterior").await;
        house.chat("b", current.id, "aba atual").await;
        let event = take(&mut rx_a, |ev| matches!(ev, Event::Chat { .. })).await;
        assert!(matches!(event, Event::Chat { text, .. } if text == "aba atual"));

        house
            .move_to(
                "a",
                observer.id,
                Point {
                    x: observer_position.x + 1,
                    y: observer_position.y,
                },
            )
            .await;
        take(
            &mut rx_a,
            |ev| matches!(ev, Event::AvatarMoved { user_id, .. } if user_id == "a"),
        )
        .await;
        let (tx_check, mut rx_check) = mpsc::channel(8);
        let _check = house.join(person("c", "caio"), tx_check).await.unwrap();
        let avatars = snapshot(&mut rx_check).await;
        let bia = avatars.iter().find(|a| a.user_id == "b").unwrap();
        assert_eq!((bia.x, bia.y), (original.x, original.y));

        house.leave("b", current.id).await;
        let (tx_back, mut rx_back) = mpsc::channel(8);
        let back = house.join(person("b", "bia"), tx_back).await.unwrap();
        assert!(back.id > current.id);
        snapshot(&mut rx_back).await;
        house.leave("b", old.id).await;
        house.chat("b", back.id, "voltei").await;
        let event = take(&mut rx_a, |ev| matches!(ev, Event::Chat { .. })).await;
        assert!(matches!(event, Event::Chat { text, .. } if text == "voltei"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn replacement_is_observable_when_the_old_event_channel_wakes() {
        use std::task::{Context, Wake, Waker};

        struct ObserveReplacement(Mutex<(Session, Option<bool>)>);

        impl Wake for ObserveReplacement {
            fn wake(self: Arc<Self>) {
                let mut state = self.0.lock().unwrap();
                state.1 = Some(state.0.was_replaced());
            }
        }

        let house = House::spawn("ana".into(), DEFAULT_TICK, |_| {});
        let (tx_old, mut rx_old) = mpsc::channel(8);
        let old = house.join(person("a", "ana"), tx_old).await.unwrap();
        snapshot(&mut rx_old).await;

        // O fechamento do canal acorda o consumidor ainda na chamada que descarta o sender.
        let probe = Arc::new(ObserveReplacement(Mutex::new((old, None))));
        let waker = Waker::from(probe.clone());
        assert!(rx_old
            .poll_recv(&mut Context::from_waker(&waker))
            .is_pending());

        let (tx_current, mut rx_current) = mpsc::channel(8);
        let _current = house.join(person("a", "ana"), tx_current).await.unwrap();
        snapshot(&mut rx_current).await;
        assert_eq!(probe.0.lock().unwrap().1, Some(true));
    }

    #[test]
    fn session_drop_releases_its_seat_outside_the_runtime_with_a_full_mailbox() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let (house, _observer, mut rx_observer, departing) = runtime.block_on(async {
            let house = House::spawn("ana".into(), DEFAULT_TICK, |_| {});
            let (tx_observer, mut rx_observer) = mpsc::channel(8);
            let observer = house.join(person("a", "ana"), tx_observer).await.unwrap();
            snapshot(&mut rx_observer).await;
            let (tx_departing, _rx_departing) = mpsc::channel(8);
            let departing = house.join(person("b", "bia"), tx_departing).await.unwrap();
            (house, observer, rx_observer, departing)
        });

        for _ in 0..house.cmds.max_capacity() {
            house
                .cmds
                .try_send(Command::Chat {
                    user_id: "b".into(),
                    session_id: departing.id(),
                    text: String::new(),
                })
                .unwrap();
        }
        assert_eq!(house.cmds.capacity(), 0);
        drop(departing);

        runtime.block_on(async {
            let left = take(&mut rx_observer, |event| {
                matches!(event, Event::AvatarLeft { .. })
            })
            .await;
            assert!(matches!(left, Event::AvatarLeft { user_id } if user_id == "b"));
        });
    }

    #[tokio::test]
    async fn cancelled_join_releases_its_seat_even_when_the_reply_was_sent() {
        let house = House::spawn("ana".into(), DEFAULT_TICK, |_| {});
        let (tx_a, mut rx_a) = mpsc::channel(16);
        let _observer = house.join(person("a", "ana"), tx_a).await.unwrap();
        let (tx_cancel, mut rx_cancel) = mpsc::channel(8);
        let mut pending = Box::pin(house.join(person("b", "bia"), tx_cancel));
        assert!(futures_util::poll!(&mut pending).is_pending());
        assert_eq!(snapshot(&mut rx_cancel).await.len(), 2);
        drop(pending);
        let event = take(&mut rx_a, |ev| matches!(ev, Event::AvatarLeft { .. })).await;
        assert!(matches!(event, Event::AvatarLeft { user_id } if user_id == "b"));
        let (tx_c, mut rx_c) = mpsc::channel(8);
        let _next = house.join(person("c", "caio"), tx_c).await.unwrap();
        let avatars = snapshot(&mut rx_c).await;
        assert_eq!(avatars.len(), 2);
        assert!(!avatars.iter().any(|avatar| avatar.user_id == "b"));
    }

    #[tokio::test]
    async fn cancelled_first_join_retires_the_empty_actor() {
        let manager = Arc::new(Manager::new());
        let (tx, mut rx) = mpsc::channel(8);
        let mut pending = Box::pin(manager.join("ana", person("a", "ana"), tx));
        assert!(futures_util::poll!(&mut pending).is_pending());
        let house = manager.get_or_create("ana");
        drop(pending);

        tokio::time::timeout(Duration::from_secs(1), house.cmds.closed())
            .await
            .expect("timeout encerrando a casa vazia");
        assert!(rx.recv().await.is_none());
        assert!(manager.houses.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn rejoin_racing_the_final_leave_gets_a_live_actor() {
        tokio::time::timeout(Duration::from_secs(2), async {
            let manager = Arc::new(Manager::new());
            let (tx, _rx) = mpsc::channel(8);
            let (retiring, old) = manager.join("ana", person("a", "ana"), tx).await.unwrap();
            let (tx, mut rx) = mpsc::channel(8);

            // O leave entra primeiro na fila, antes do join buscar a casa no gerente.
            let ((), joined) = tokio::join!(
                biased;
                retiring.leave("a", old.id),
                manager.join("ana", person("a", "ana"), tx),
            );
            let (house, _session) = joined.unwrap();
            assert!(!retiring.cmds.same_channel(&house.cmds));
            let avatars = snapshot(&mut rx).await;
            assert_eq!(avatars.len(), 1);
            assert_eq!(avatars[0].user_id, "a");
        })
        .await
        .expect("timeout na corrida entre a saída e a volta");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn last_seat_admits_exactly_one_distinct_contender() {
        for round in 0..20 {
            tokio::time::timeout(Duration::from_secs(2), last_seat_round())
                .await
                .unwrap_or_else(|_| panic!("timeout na rodada {round}"));
        }
    }

    async fn last_seat_round() {
        let house = House::spawn("ana".into(), DEFAULT_TICK, |_| {});
        let mut incumbents = Vec::new();
        for i in 0..(MAX_GALERA - 1) {
            let mut avatar = if i == 0 {
                person("a", "ana")
            } else {
                person(&format!("inc-{i}"), &format!("pessoa-{i}"))
            };
            avatar.is_owner = i == 0;
            let (tx, rx) = mpsc::channel(16);
            let session = house.join(avatar, tx).await.unwrap();
            incumbents.push((session, rx));
        }
        for (index, (_, rx)) in incumbents.iter_mut().enumerate() {
            snapshot(rx).await;
            for _ in index + 1..MAX_GALERA - 1 {
                take(rx, |event| matches!(event, Event::AvatarJoined { .. })).await;
            }
        }

        const CONTENDERS: usize = 4;
        let barrier = Arc::new(tokio::sync::Barrier::new(CONTENDERS));
        let mut tasks = Vec::new();
        for i in 0..CONTENDERS {
            let house = house.clone();
            let barrier = barrier.clone();
            tasks.push(tokio::spawn(async move {
                let id = format!("candidato-{i}");
                let avatar = person(&id, &id);
                let (tx, rx) = mpsc::channel(8);
                barrier.wait().await;
                let result = house.join(avatar.clone(), tx).await;
                (avatar, rx, result)
            }));
        }
        let mut winners = Vec::new();
        let mut losers = Vec::new();
        for task in tasks {
            let (avatar, rx, result) = task.await.unwrap();
            match result {
                Ok(session) => winners.push((avatar.user_id, rx, session)),
                Err(JoinError::Full) => losers.push(avatar),
                Err(err) => panic!("esperava uma admissão ou casa lotada: {err}"),
            }
        }
        assert_eq!(winners.len(), 1);
        assert_eq!(losers.len(), CONTENDERS - 1);
        let (winner_id, mut winner_rx, winner) = winners.pop().unwrap();
        let avatars = snapshot(&mut winner_rx).await;
        let unique: HashSet<_> = avatars
            .iter()
            .map(|avatar| avatar.user_id.as_str())
            .collect();
        assert_eq!(avatars.len(), MAX_GALERA);
        assert_eq!(unique.len(), MAX_GALERA);
        assert!(avatars
            .iter()
            .any(|avatar| avatar.user_id == "a" && avatar.is_owner));
        assert!(unique.contains(winner_id.as_str()));

        house.leave(&winner_id, winner.id).await;
        for (_, rx) in &mut incumbents {
            assert!(
                matches!(rx.try_recv(), Ok(Event::AvatarJoined { avatar }) if avatar.user_id == winner_id)
            );
            assert!(
                matches!(rx.try_recv(), Ok(Event::AvatarLeft { user_id }) if user_id == winner_id)
            );
            assert!(matches!(
                rx.try_recv(),
                Err(mpsc::error::TryRecvError::Empty)
            ));
        }

        let (tx, mut rx) = mpsc::channel(8);
        let loser = losers.pop().unwrap();
        let loser_id = loser.user_id.clone();
        let _admitted = house.join(loser, tx).await.unwrap();
        let avatars = snapshot(&mut rx).await;
        assert_eq!(avatars.len(), MAX_GALERA);
        assert!(avatars.iter().any(|avatar| avatar.user_id == loser_id));

        let (tx, mut rx) = mpsc::channel(8);
        let mut owner = person("a", "ana");
        owner.is_owner = true;
        let reconnect = house.join(owner, tx).await.unwrap();
        assert!(reconnect.id > incumbents[0].0.id);
        assert_eq!(snapshot(&mut rx).await.len(), MAX_GALERA);
    }
}

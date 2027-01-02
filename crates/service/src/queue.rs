// SPDX-License-Identifier: GPL-2.0-or-later
//! What a conversation still has to write (section 6.1). A thread of its own writes, so that the
//! service goes on reading however much it has to say. What waits is counted: otherwise an account
//! that asks and never reads could fill the memory.

use crate::wire::put;
use circles_core::Res;
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;

/// Far above what an honest conversation has waiting: 1000 offers, and one answer of 256 KiB.
pub const MOST: usize = 4 << 20;

pub struct Queue {
    tx: Sender<Vec<u8>>,
    waiting: Arc<AtomicUsize>,
    writer: JoinHandle<Res<()>>,
}

impl Queue {
    /// `seal` turns a message into the frame that goes out, in this order.
    pub fn new(mut to: TcpStream, mut seal: impl FnMut(&[u8]) -> Res<Vec<u8>> + Send + 'static) -> Queue {
        let (tx, rx) = channel::<Vec<u8>>();
        let waiting = Arc::new(AtomicUsize::new(0));
        let w = waiting.clone();
        let writer = std::thread::spawn(move || {
            let r = rx.iter().try_for_each(|m| {
                put(&mut to, &seal(&m)?)?;
                w.fetch_sub(m.len(), SeqCst);
                Ok(())
            });
            if r.is_err() {
                let _ = to.shutdown(Shutdown::Both);
            }
            r
        });
        Queue { tx, waiting, writer }
    }

    /// An error ends the conversation.
    pub fn send(&self, messages: Vec<Vec<u8>>) -> Res<()> {
        for m in messages {
            if self.waiting.fetch_add(m.len(), SeqCst) + m.len() > MOST {
                return Err("too much waits to be read by the other side".into());
            }
            self.tx.send(m).map_err(|_| "can't write")?;
        }
        Ok(())
    }

    /// Writes the rest, unless the connection is closed.
    pub fn end(self) -> Res<()> {
        drop(self.tx);
        self.writer.join().map_err(|_| "the writer failed".to_string())?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::get;
    use std::net::TcpListener;

    fn pair() -> (TcpStream, TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        (a, l.accept().unwrap().0)
    }

    #[test]
    fn who_never_reads_is_cut_off() {
        let (a, _never_read) = pair();
        let q = Queue::new(a.try_clone().unwrap(), |m| Ok(m.to_vec()));
        let sent = (0..50_000).take_while(|_| q.send(vec![vec![7; 60_000]]).is_ok()).count();
        // what the system's own buffers took comes on top
        assert!(sent * 60_000 > MOST - 60_000 && sent * 60_000 < MOST + (32 << 20), "{sent}");
        assert!(q.waiting.load(SeqCst) <= MOST + 60_000);
        a.shutdown(Shutdown::Both).unwrap();
        assert!(q.end().is_err());
    }

    #[test]
    fn who_reads_gets_everything_in_order() {
        let (a, mut b) = pair();
        let q = Queue::new(a, |m| Ok(m.to_vec()));
        for i in 0..400u32 {
            q.send(vec![[&i.to_be_bytes()[..], &[7; 50_000]].concat()]).unwrap();
            assert_eq!(get(&mut b, 65_535).unwrap()[..4], i.to_be_bytes());
        }
        q.end().unwrap();
    }
}

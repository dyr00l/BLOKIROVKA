//! Потоковые обёртки Shadowsocks AEAD: шифрование на запись и чтение.
//!
//! Формат кадра: `[длина 2 байта + тег][данные + тег]`, у каждого
//! направления свой счётчик nonce. Соль ответа сервер присылает первой,
//! поэтому `Reader` читает её лениво - иначе туннель ждал бы данных,
//! которых сервер ещё не получил.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use super::crypto::{Cipher, MAX_CHUNK, Method, TAG_LEN};

pub struct Writer<W> {
    inner: W,
    cipher: Cipher,
    pending: Vec<u8>,
    pos: usize,
}

impl<W> Writer<W> {
    pub fn new(inner: W, cipher: Cipher) -> Self {
        Self {
            inner,
            cipher,
            pending: Vec::new(),
            pos: 0,
        }
    }
}

impl<W: AsyncWrite + Unpin> Writer<W> {
    fn flush_pending(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        while self.pos < self.pending.len() {
            match Pin::new(&mut self.inner).poll_write(cx, &self.pending[self.pos..]) {
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(io::Error::from(io::ErrorKind::WriteZero)));
                }
                Poll::Ready(Ok(n)) => self.pos += n,
                Poll::Ready(Err(err)) => return Poll::Ready(Err(err)),
                Poll::Pending => return Poll::Pending,
            }
        }
        self.pending.clear();
        self.pos = 0;
        Poll::Ready(Ok(()))
    }
}

impl<W: AsyncWrite + Unpin> AsyncWrite for Writer<W> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = &mut *self;
        // Сначала дописываем то, что осталось от прошлого вызова.
        match this.flush_pending(cx) {
            Poll::Ready(Ok(())) => {}
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(err)) => return Poll::Ready(Err(err)),
        }
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }

        let mut pending = Vec::with_capacity(buf.len() + (buf.len() / MAX_CHUNK + 1) * 18);
        for chunk in buf.chunks(MAX_CHUNK) {
            let len = (chunk.len() as u16).to_be_bytes();
            let sealed_len = match this.cipher.seal(&len) {
                Ok(v) => v,
                Err(err) => return Poll::Ready(Err(io::Error::other(err.to_string()))),
            };
            let sealed = match this.cipher.seal(chunk) {
                Ok(v) => v,
                Err(err) => return Poll::Ready(Err(io::Error::other(err.to_string()))),
            };
            pending.extend_from_slice(&sealed_len);
            pending.extend_from_slice(&sealed);
        }
        this.pending = pending;
        this.pos = 0;
        // Данные приняты в буфер - даже если сокет сейчас занят, писать
        // их будем при следующем poll_write/poll_flush.
        if let Poll::Ready(Err(err)) = this.flush_pending(cx) {
            return Poll::Ready(Err(err));
        }
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = &mut *self;
        match this.flush_pending(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(err)) => Poll::Ready(Err(err)),
            Poll::Ready(Ok(())) => Pin::new(&mut this.inner).poll_flush(cx),
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = &mut *self;
        match this.flush_pending(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Err(err)) => Poll::Ready(Err(err)),
            Poll::Ready(Ok(())) => Pin::new(&mut this.inner).poll_shutdown(cx),
        }
    }
}

enum Stage {
    Salt,
    Length,
    Payload(usize),
}

pub struct Reader<R> {
    inner: R,
    method: Method,
    master: Vec<u8>,
    cipher: Option<Cipher>,
    stage: Stage,
    raw: Vec<u8>,
    buf: Vec<u8>,
    pos: usize,
    eof: bool,
}

impl<R> Reader<R> {
    pub fn new(inner: R, method: Method, master: Vec<u8>) -> Self {
        Self {
            inner,
            method,
            master,
            cipher: None,
            stage: Stage::Salt,
            raw: Vec::new(),
            buf: Vec::new(),
            pos: 0,
            eof: false,
        }
    }
}

impl<R: AsyncRead + Unpin> Reader<R> {
    fn want(&self) -> usize {
        match self.stage {
            Stage::Salt => self.method.key_len(),
            Stage::Length => 2 + TAG_LEN,
            Stage::Payload(len) => len + TAG_LEN,
        }
    }

    fn fill_raw(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let want = self.want();
        while self.raw.len() < want {
            let mut tmp = [0u8; 4096];
            let need = (want - self.raw.len()).min(tmp.len());
            let mut rb = ReadBuf::new(&mut tmp[..need]);
            match Pin::new(&mut self.inner).poll_read(cx, &mut rb) {
                Poll::Ready(Ok(())) => {
                    let n = rb.filled().len();
                    if n == 0 {
                        // Конец потока на границе кадра - это нормальное
                        // закрытие; посреди кадра - ошибка.
                        if self.raw.is_empty() && matches!(self.stage, Stage::Length) {
                            self.eof = true;
                            return Poll::Ready(Ok(()));
                        }
                        return Poll::Ready(Err(io::Error::from(io::ErrorKind::UnexpectedEof)));
                    }
                    self.raw.extend_from_slice(rb.filled());
                }
                Poll::Ready(Err(err)) => return Poll::Ready(Err(err)),
                Poll::Pending => return Poll::Pending,
            }
        }
        Poll::Ready(Ok(()))
    }

    /// Продвигает состояние на один кадр. `Ok(false)` - пока нет данных.
    fn advance(&mut self) -> io::Result<bool> {
        match self.stage {
            Stage::Salt => {
                let salt = std::mem::take(&mut self.raw);
                let cipher = Cipher::new(self.method, &self.master, &salt)
                    .map_err(|e| io::Error::other(e.to_string()))?;
                self.cipher = Some(cipher);
                self.stage = Stage::Length;
                Ok(true)
            }
            Stage::Length => {
                let mut raw = std::mem::take(&mut self.raw);
                let cipher = self
                    .cipher
                    .as_mut()
                    .ok_or_else(|| io::Error::other("Shadowsocks: нет ключа"))?;
                let plain = cipher
                    .open(&mut raw)
                    .map_err(|e| io::Error::other(e.to_string()))?;
                if plain.len() != 2 {
                    return Err(io::Error::other("Shadowsocks: неверная длина блока"));
                }
                let len = u16::from_be_bytes([plain[0], plain[1]]) as usize;
                if len == 0 || len > MAX_CHUNK {
                    return Err(io::Error::other("Shadowsocks: длина вне диапазона"));
                }
                self.stage = Stage::Payload(len);
                Ok(true)
            }
            Stage::Payload(_) => {
                let mut raw = std::mem::take(&mut self.raw);
                let cipher = self
                    .cipher
                    .as_mut()
                    .ok_or_else(|| io::Error::other("Shadowsocks: нет ключа"))?;
                let plain = cipher
                    .open(&mut raw)
                    .map_err(|e| io::Error::other(e.to_string()))?;
                self.buf = plain;
                self.pos = 0;
                self.stage = Stage::Length;
                Ok(false)
            }
        }
    }
}

impl<R: AsyncRead + Unpin> AsyncRead for Reader<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = &mut *self;
        loop {
            if this.pos < this.buf.len() {
                let n = (this.buf.len() - this.pos).min(buf.remaining());
                buf.put_slice(&this.buf[this.pos..this.pos + n]);
                this.pos += n;
                return Poll::Ready(Ok(()));
            }
            if this.eof || buf.remaining() == 0 {
                return Poll::Ready(Ok(()));
            }
            match this.fill_raw(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(err)) => return Poll::Ready(Err(err)),
                Poll::Ready(Ok(())) => {}
            }
            if this.eof {
                return Poll::Ready(Ok(()));
            }
            if !this.advance()? {
                continue;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    #[tokio::test]
    async fn roundtrip_through_memory_pipe() {
        let master = super::super::crypto::evp_bytes_to_key(b"pass", 32);
        let salt = vec![9u8; 32];
        let mut enc = Cipher::new(Method::Chacha20IetfPoly1305, &master, &salt).unwrap();
        let mut out = Vec::new();
        out.extend_from_slice(&salt);
        let frame = super::super::protocol::ss_frame(&mut enc, b"payload").unwrap();
        out.extend_from_slice(&frame);

        let (mut tx, rx) = tokio::io::duplex(1024);
        tx.write_all(&out).await.unwrap();
        drop(tx);

        let mut reader = Reader::new(rx, Method::Chacha20IetfPoly1305, master);
        let mut buf = Vec::new();
        reader.read_to_end(&mut buf).await.unwrap();
        assert_eq!(buf, b"payload");
    }
}

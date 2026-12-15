//! MTProto obfuscated2 framing. Only the transport header and packet lengths
//! are inspected. The original bytes, including the 64-byte init, go on the wire.
use aes::cipher::{KeyIvInit, StreamCipher, StreamCipherSeek};
use std::io;
use tokio::io::{AsyncRead, AsyncReadExt};

type Cipher = ctr::Ctr128BE<aes::Aes256>;
pub(crate) const MAX_PACKET: usize = 4 * 1024 * 1024;

pub(crate) struct Framing {
    cipher: Cipher,
    offset: u64,
    abridged: bool,
    pub hint: i16,
}

impl Framing {
    pub fn parse(init: &[u8; 64]) -> io::Result<Self> {
        let mut cipher = Cipher::new_from_slices(&init[8..40], &init[40..56]).unwrap();
        let mut header = *init;
        cipher.apply_keystream(&mut header);
        let tag = u32::from_le_bytes(header[56..60].try_into().unwrap());
        let abridged = match tag {
            0xefefefef => true,
            0xeeeeeeee | 0xdddddddd => false,
            _ => return Err(io::Error::other("Ожидается MTProto obfuscated2")),
        };
        Ok(Self {
            cipher,
            offset: 64,
            abridged,
            hint: i16::from_le_bytes([header[60], header[61]]),
        })
    }

    /// Keep a full MTProto packet in one WS message even if TCP segments it,
    /// or coalesces several packets in the same read.
    pub async fn read(&mut self, stream: &mut (impl AsyncRead + Unpin)) -> io::Result<Vec<u8>> {
        let mut prefix = [0; 4];
        stream.read_exact(&mut prefix[..1]).await?;
        let mut clear = prefix;
        self.cipher.apply_keystream(&mut clear[..1]);
        let short = self.abridged && (clear[0] & 0x7f) != 0x7f;
        let (size, n) = if short {
            (usize::from(clear[0] & 0x7f) * 4, 1)
        } else {
            stream.read_exact(&mut prefix[1..]).await?;
            clear[1..].copy_from_slice(&prefix[1..]);
            self.cipher.apply_keystream(&mut clear[1..]);
            let word = u32::from_le_bytes(clear);
            let len = if self.abridged {
                (word >> 8) * 4
            } else {
                word & 0x7fff_ffff
            };
            (len as usize, 4)
        };
        if !(1..=MAX_PACKET).contains(&size) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Недопустимая длина MTProto",
            ));
        }
        let mut packet = Vec::with_capacity((n + size).min(16384));
        packet.extend_from_slice(&prefix[..n]);
        // Grow with received bytes, not with an untrusted size declaration.
        let mut body = stream.take(size as u64);
        body.read_to_end(&mut packet).await?;
        if packet.len() != n + size {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.offset += packet.len() as u64;
        self.cipher.seek(self.offset);
        Ok(packet)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rand::RngCore;

    pub fn client(dc: i16, tag: u8) -> ([u8; 64], Cipher, Cipher) {
        let mut init = [0u8; 64];
        rand::thread_rng().fill_bytes(&mut init);
        init[0] = 0x27;
        init[56..60].fill(tag);
        init[60..62].copy_from_slice(&dc.to_le_bytes());
        let mut enc = Cipher::new_from_slices(&init[8..40], &init[40..56]).unwrap();
        let mut reverse = init[8..56].to_vec();
        reverse.reverse();
        let dec = Cipher::new_from_slices(&reverse[..32], &reverse[32..]).unwrap();
        let mut tmp = init;
        enc.apply_keystream(&mut tmp);
        init[56..].copy_from_slice(&tmp[56..]);
        (init, enc, dec)
    }

    #[tokio::test]
    async fn encrypted_packet_boundaries_are_preserved() {
        for tag in [0xef, 0xee, 0xdd] {
            let (init, mut enc, _) = client(-4, tag);
            let mut reader = Framing::parse(&init).unwrap();
            assert_eq!(reader.hint, -4);
            let mut frames = vec![];
            for words in [1u32, 126, 127, 128, 16384, 44] {
                let mut data = match tag {
                    0xef if words < 127 => vec![words as u8 | 128],
                    0xef => ((words << 8) | 127).to_le_bytes().to_vec(),
                    _ => (0x80000000 | (words * 4)).to_le_bytes().to_vec(),
                };
                data.resize(data.len() + words as usize * 4, 42);
                enc.apply_keystream(&mut data);
                frames.push(data);
            }
            let bytes = frames.concat();
            let mut input = &bytes[..];
            for frame in frames {
                assert_eq!(reader.read(&mut input).await.unwrap(), frame);
            }
            assert!(input.is_empty());
        }
    }

    #[tokio::test]
    async fn invalid_tag_and_oversize_are_rejected() {
        assert!(Framing::parse(&client(2, 0xfe).0).is_err());
        let (init, mut enc, _) = client(2, 0xee);
        let mut bytes = 0x7fffffffu32.to_le_bytes();
        enc.apply_keystream(&mut bytes);
        assert!(
            Framing::parse(&init)
                .unwrap()
                .read(&mut &bytes[..])
                .await
                .is_err()
        );
    }
}

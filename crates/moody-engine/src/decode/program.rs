//! The sound of an MPEG-1 or MPEG-2 program stream (`.mpg`, `.vob`): the packets of its
//! first MPEG audio stream, unwrapped, in order. Video and other streams are stepped over
//! by their length, so start codes inside them are never mistaken for the stream's own.

use super::{MpegAudio, refused};
use crate::Error;
use std::fs::File;
use std::io::{BufReader, ErrorKind, Read};
use std::path::Path;

const PACK: u8 = 0xBA;
const END: u8 = 0xB9;
/// The stream ids of MPEG audio: 0xC0 to 0xDF.
const AUDIO: std::ops::RangeInclusive<u8> = 0xC0..=0xDF;

pub(super) fn decode(path: &Path, audio: &mut MpegAudio) -> Result<(), Error> {
    let io = |e: std::io::Error| Error(format!("{}: {e}", path.display()));
    let mut file = BufReader::with_capacity(1 << 16, File::open(path).map_err(io)?);
    let mut first = [0u8; 4];
    let got = read_up_to(&mut file, &mut first).map_err(io)?;
    // A transport stream (camcorders' `.mts`, broadcasts) packs in 188 bytes, each from 0x47.
    if got > 0 && first[0] == 0x47 {
        return Err(refused(path, "is an MPEG transport stream, which Moody cannot read yet"));
    }
    if got < 4 || first[..3] != [0, 0, 1] {
        return Err(refused(path, "is not an MPEG program stream"));
    }
    let mut code = first[3];
    let mut stream = None;
    let mut packet = Vec::new();
    loop {
        match code {
            PACK => skip_pack(&mut file).map_err(io)?,
            END => {}
            0xBB..=0xFF => {
                let mut len = [0u8; 2];
                file.read_exact(&mut len).map_err(io)?;
                let len = u16::from_be_bytes(len) as usize;
                if AUDIO.contains(&code) && *stream.get_or_insert(code) == code {
                    packet.resize(len, 0);
                    file.read_exact(&mut packet).map_err(io)?;
                    if let Some(payload) = payload(&packet) {
                        audio.push(payload)?;
                    }
                } else {
                    std::io::copy(&mut (&mut file).take(len as u64), &mut std::io::sink()).map_err(io)?;
                }
            }
            // Video's own start codes, where a stream holds bare video: not packets.
            _ => {}
        }
        match next_start_code(&mut file).map_err(io)? {
            Some(next) => code = next,
            None => break,
        }
    }
    if stream.is_none() {
        return Err(refused(path, "has no MPEG audio: its sound, if any, is in a format Moody cannot read"));
    }
    Ok(())
}

/// Steps over a pack header, after its start code: 8 bytes in MPEG-1, 10 and stuffing in
/// MPEG-2 (its first two bits are `01`).
fn skip_pack(file: &mut impl Read) -> std::io::Result<()> {
    let mut head = [0u8; 10];
    file.read_exact(&mut head[..1])?;
    if head[0] >> 6 == 0b01 {
        file.read_exact(&mut head[1..10])?;
        let stuffing = (head[9] & 0x07) as u64;
        std::io::copy(&mut file.take(stuffing), &mut std::io::sink())?;
    } else {
        file.read_exact(&mut head[1..8])?;
    }
    Ok(())
}

/// What a packet carries, after its header: MPEG-2's says its own length; MPEG-1's is
/// stuffing, a buffer size and the time stamps, each told by its first bits.
fn payload(packet: &[u8]) -> Option<&[u8]> {
    if packet.first()? >> 6 == 0b10 {
        let len = *packet.get(2)? as usize;
        return packet.get(3 + len..);
    }
    let mut i = 0;
    while *packet.get(i)? == 0xFF {
        i += 1;
    }
    if packet[i] >> 6 == 0b01 {
        i += 2;
    }
    i += match packet.get(i)? >> 4 {
        0b0010 => 5,
        0b0011 => 10,
        _ if packet[i] == 0x0F => 1,
        _ => return None,
    };
    packet.get(i..)
}

/// The id after the next `00 00 01`, or `None` at the end of the file.
fn next_start_code(file: &mut impl Read) -> std::io::Result<Option<u8>> {
    let mut seen = u32::MAX;
    let mut byte = [0u8; 1];
    loop {
        match file.read_exact(&mut byte) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }
        if seen & 0xFF_FFFF == 0x00_0001 {
            return Ok(Some(byte[0]));
        }
        seen = (seen << 8) | byte[0] as u32;
    }
}

fn read_up_to(file: &mut impl Read, into: &mut [u8]) -> std::io::Result<usize> {
    let mut got = 0;
    while got < into.len() {
        match file.read(&mut into[got..])? {
            0 => break,
            n => got += n,
        }
    }
    Ok(got)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packet_header_of_either_mpeg_is_stepped_over() {
        // MPEG-2: flags, then a header of 5 bytes (a time stamp).
        assert_eq!(payload(&[0x80, 0x80, 5, 1, 2, 3, 4, 5, 0xAA]), Some(&[0xAA][..]));
        // MPEG-1: stuffing, a buffer size, a time stamp.
        assert_eq!(payload(&[0xFF, 0xFF, 0x40, 0x00, 0x21, 0, 0, 0, 0, 0xBB]), Some(&[0xBB][..]));
        // MPEG-1 with no time stamp.
        assert_eq!(payload(&[0x0F, 0xCC]), Some(&[0xCC][..]));
    }

    #[test]
    fn a_start_code_is_found_across_any_bytes_before_it() {
        let bytes = [7u8, 0, 0, 0, 1, 0xC0, 9];
        let mut r = &bytes[..];
        assert_eq!(next_start_code(&mut r).unwrap(), Some(0xC0));
        assert_eq!(next_start_code(&mut r).unwrap(), None);
    }
}

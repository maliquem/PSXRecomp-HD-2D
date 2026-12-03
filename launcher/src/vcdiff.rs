//! VCDIFF decoder (RFC 3284) with xdelta3's two additions: the application
//! header and each window's Adler-32. Patches with secondary compression or a
//! custom code table are refused (xdelta3 -S none and the default table:
//! what the patches the launcher takes use).

use std::io::{self, Read, Seek, SeekFrom, Write};

#[derive(Debug, PartialEq)]
pub enum Error {
    /// Reading the patch, the source or the target made.
    Io,
    /// Writing the target.
    Write,
    NotVcdiff,
    Unsupported(&'static str),
    Corrupt(&'static str),
    /// A window's Adler-32 differs: the patch is for another source.
    Checksum,
    Cancelled,
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        if e.kind() == io::ErrorKind::UnexpectedEof { Error::Corrupt("ends early") } else { Error::Io }
    }
}

/// A window bigger than this is no patch the launcher takes (xdelta3's are 8 MB).
const MAX_WINDOW: u64 = 1 << 30;

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Noop,
    Add,
    Run,
    Copy(u8),
}

#[derive(Clone, Copy)]
struct Inst {
    op: Op,
    size: u8,
}

const fn inst(op: Op, size: u8) -> Inst {
    Inst { op, size }
}

/// RFC 3284 section 5.6.
fn code_table() -> [[Inst; 2]; 256] {
    let noop = inst(Op::Noop, 0);
    let mut t = [[noop; 2]; 256];
    let mut i = 0;
    let mut put = |pair: [Inst; 2]| {
        t[i] = pair;
        i += 1;
    };
    put([inst(Op::Run, 0), noop]);
    for s in 0..18 {
        put([inst(Op::Add, s), noop]);
    }
    for m in 0..9 {
        put([inst(Op::Copy(m), 0), noop]);
        for s in 4..19 {
            put([inst(Op::Copy(m), s), noop]);
        }
    }
    for m in 0..6 {
        for a in 1..5 {
            for c in 4..7 {
                put([inst(Op::Add, a), inst(Op::Copy(m), c)]);
            }
        }
    }
    for m in 6..9 {
        for a in 1..5 {
            put([inst(Op::Add, a), inst(Op::Copy(m), 4)]);
        }
    }
    for m in 0..9 {
        put([inst(Op::Copy(m), 4), inst(Op::Add, 1)]);
    }
    debug_assert_eq!(i, 256);
    t
}

fn read_byte(r: &mut impl Read) -> Result<Option<u8>, Error> {
    let mut b = [0u8];
    Ok(if r.read(&mut b)? == 0 { None } else { Some(b[0]) })
}

fn read_int(r: &mut impl Read) -> Result<u64, Error> {
    let mut v = 0u64;
    for _ in 0..10 {
        let b = read_byte(r)?.ok_or(Error::Corrupt("ends early"))?;
        if v >> 57 != 0 {
            return Err(Error::Corrupt("number too big"));
        }
        v = v << 7 | (b & 0x7f) as u64;
        if b < 0x80 {
            return Ok(v);
        }
    }
    Err(Error::Corrupt("number too long"))
}

/// One of a window's sections, read from the front.
struct Cur<'a> {
    b: &'a [u8],
}

impl<'a> Cur<'a> {
    fn take(&mut self, n: u64) -> Result<&'a [u8], Error> {
        if n > self.b.len() as u64 {
            return Err(Error::Corrupt("section too short"));
        }
        let (head, rest) = self.b.split_at(n as usize);
        self.b = rest;
        Ok(head)
    }

    fn byte(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }

    fn int(&mut self) -> Result<u64, Error> {
        let mut b = self.b;
        let v = read_int(&mut b).map_err(|_| Error::Corrupt("bad number"))?;
        self.b = b;
        Ok(v)
    }
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}

/// Writes the target to `out` from `source` and the `patch`; `out` is read back
/// for windows that copy from the target already made. `progress` gets the
/// bytes written after each window and stops the work when it says false.
/// Returns the target's size.
pub fn apply<P, S, O>(patch: &mut P, source: &mut S, out: &mut O, progress: &mut dyn FnMut(u64) -> bool) -> Result<u64, Error>
where
    P: Read,
    S: Read + Seek,
    O: Read + Write + Seek,
{
    let mut magic = [0u8; 4];
    patch.read_exact(&mut magic).map_err(|_| Error::NotVcdiff)?;
    if magic != [0xd6, 0xc3, 0xc4, 0] {
        return Err(Error::NotVcdiff);
    }
    let hdr = read_byte(patch)?.ok_or(Error::NotVcdiff)?;
    if hdr & 1 != 0 {
        return Err(Error::Unsupported("secondary compression"));
    }
    if hdr & 2 != 0 {
        return Err(Error::Unsupported("custom code table"));
    }
    if hdr & !7 != 0 {
        return Err(Error::Corrupt("bad header"));
    }
    if hdr & 4 != 0 {
        let n = read_int(patch)?;
        io::copy(&mut patch.take(n), &mut io::sink())?;
    }
    let table = code_table();
    let (mut seg, mut delta, mut t) = (Vec::new(), Vec::new(), Vec::new());
    let mut written = 0u64;
    while let Some(win) = read_byte(patch)? {
        if win & !7 != 0 || win & 3 == 3 {
            return Err(Error::Corrupt("bad window"));
        }
        seg.clear();
        if win & 3 != 0 {
            let (len, pos) = (read_int(patch)?, read_int(patch)?);
            if len > MAX_WINDOW {
                return Err(Error::Corrupt("window too big"));
            }
            seg.resize(len as usize, 0);
            if win & 1 != 0 {
                source.seek(SeekFrom::Start(pos))?;
                source.read_exact(&mut seg)?;
            } else {
                if pos.checked_add(len).is_none_or(|end| end > written) {
                    return Err(Error::Corrupt("copies target not made yet"));
                }
                out.seek(SeekFrom::Start(pos))?;
                out.read_exact(&mut seg)?;
                out.seek(SeekFrom::Start(written))?;
            }
        }
        let len = read_int(patch)?;
        if len > MAX_WINDOW * 2 {
            return Err(Error::Corrupt("window too big"));
        }
        delta.resize(len as usize, 0);
        patch.read_exact(&mut delta)?;
        let mut c = Cur { b: &delta };
        let tlen = c.int()?;
        if tlen > MAX_WINDOW {
            return Err(Error::Corrupt("window too big"));
        }
        if c.byte()? != 0 {
            return Err(Error::Unsupported("secondary compression"));
        }
        let (data_len, inst_len, addr_len) = (c.int()?, c.int()?, c.int()?);
        let sum = if win & 4 != 0 { Some(u32::from_be_bytes(c.take(4)?.try_into().unwrap())) } else { None };
        let (mut data, mut insts, mut addrs) = (Cur { b: c.take(data_len)? }, Cur { b: c.take(inst_len)? }, Cur { b: c.take(addr_len)? });

        t.clear();
        let seg_len = seg.len() as u64;
        let (mut near, mut next, mut same) = ([0u64; 4], 0, [0u64; 768]);
        while !insts.b.is_empty() {
            for i in table[insts.byte()? as usize] {
                if i.op == Op::Noop {
                    continue;
                }
                let size = if i.size == 0 { insts.int()? } else { i.size as u64 };
                if t.len() as u64 + size > tlen {
                    return Err(Error::Corrupt("window overflows"));
                }
                match i.op {
                    Op::Add => t.extend_from_slice(data.take(size)?),
                    Op::Run => {
                        let b = data.byte()?;
                        t.resize(t.len() + size as usize, b);
                    }
                    Op::Copy(mode) => {
                        let here = seg_len + t.len() as u64;
                        let addr = match mode {
                            0 => Some(addrs.int()?),
                            1 => here.checked_sub(addrs.int()?),
                            2..=5 => near[mode as usize - 2].checked_add(addrs.int()?),
                            _ => Some(same[(mode as usize - 6) * 256 + addrs.byte()? as usize]),
                        };
                        let addr = addr.filter(|&a| a < here).ok_or(Error::Corrupt("bad address"))?;
                        near[next] = addr;
                        next = (next + 1) % 4;
                        same[(addr % 768) as usize] = addr;
                        if addr + size <= seg_len {
                            t.extend_from_slice(&seg[addr as usize..(addr + size) as usize]);
                        } else {
                            // from the target itself, overlapping what it makes
                            for k in addr..addr + size {
                                let b = if k < seg_len { seg[k as usize] } else { t[(k - seg_len) as usize] };
                                t.push(b);
                            }
                        }
                    }
                    Op::Noop => {}
                }
            }
        }
        if t.len() as u64 != tlen {
            return Err(Error::Corrupt("window short"));
        }
        if sum.is_some_and(|s| s != adler32(&t)) {
            return Err(Error::Checksum);
        }
        out.write_all(&t).map_err(|_| Error::Write)?;
        written += tlen;
        if !progress(written) {
            return Err(Error::Cancelled);
        }
    }
    Ok(written)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Cursor;

    /// A VCDIFF number, as an encoder writes it.
    pub(crate) fn int(v: u64) -> Vec<u8> {
        let mut out = vec![(v & 0x7f) as u8];
        let mut v = v >> 7;
        while v != 0 {
            out.insert(0, (v & 0x7f) as u8 | 0x80);
            v >>= 7;
        }
        out
    }

    /// A window as xdelta3 writes one: source segment, sections, Adler-32.
    fn window(src: Option<(u8, u64, u64)>, target: &[u8], data: &[u8], inst: &[u8], addr: &[u8]) -> Vec<u8> {
        let mut body = int(target.len() as u64);
        body.push(0);
        for n in [data.len(), inst.len(), addr.len()] {
            body.extend(int(n as u64));
        }
        body.extend(adler32(target).to_be_bytes());
        body.extend([data, inst, addr].concat());
        let mut w = vec![src.map_or(0, |s| s.0) | 4];
        if let Some((_, len, pos)) = src {
            w.extend(int(len));
            w.extend(int(pos));
        }
        w.extend(int(body.len() as u64));
        w.extend(body);
        w
    }

    fn run(patch: &[u8], source: &[u8]) -> Result<Vec<u8>, Error> {
        let mut out = Cursor::new(Vec::new());
        apply(&mut Cursor::new(patch), &mut Cursor::new(source.to_vec()), &mut out, &mut |_| true)?;
        Ok(out.into_inner())
    }

    #[test]
    fn makes_the_target_from_source_target_and_data() {
        let source = b"0123456789abcdefghij";
        let mut patch = vec![0xd6, 0xc3, 0xc4, 0, 4];
        patch.extend(int(3));
        patch.extend(b"app");
        // window 1, on source[4..20]: COPY 6 from 2 (SELF), ADD "XY", RUN 5 'z', COPY 4 from HERE-3 (overlaps itself)
        let w1_target = b"6789abXYzzzzzzzzz";
        let inst = [19 + 3, 3, 0, 5, 19 + 16 + 1];
        let w1 = window(Some((1, 16, 4)), w1_target, b"XYz", &inst, &[2, 3]);
        patch.extend(&w1);
        // window 2, on the target made so far: COPY 0-size (size 5) from 0 in near cache mode 2 (near[0] = 0)
        let w2_target = b"6789aQ";
        let inst2 = [19 + 2 * 16, 5, 2];
        patch.extend(window(Some((2, 17, 0)), w2_target, b"Q", &inst2, &[0]));
        let target = run(&patch, source).unwrap();
        assert_eq!(target, [&w1_target[..], &w2_target[..]].concat());

        // another source breaks the window's Adler-32
        assert_eq!(run(&patch, b"0123456789ABCDEFGHIJ"), Err(Error::Checksum));
        // cut short, or no VCDIFF at all
        assert_eq!(run(&patch[..patch.len() - 3], source), Err(Error::Corrupt("ends early")));
        assert_eq!(run(b"PPF30", source), Err(Error::NotVcdiff));
        assert_eq!(run(&[0xd6, 0xc3, 0xc4, 0, 1, 2], source), Err(Error::Unsupported("secondary compression")));
        let mut out = Cursor::new(Vec::new());
        let stop = apply(&mut Cursor::new(&patch), &mut Cursor::new(source.to_vec()), &mut out, &mut |_| false);
        assert_eq!(stop, Err(Error::Cancelled));
    }

    #[test]
    fn the_table_is_the_rfc_one() {
        let t = code_table();
        let is = |i: usize, k: usize, op: Op, size: u8| t[i][k].op == op && t[i][k].size == size;
        assert!(is(0, 0, Op::Run, 0) && is(1, 0, Op::Add, 0) && is(18, 0, Op::Add, 17));
        assert!(is(19, 0, Op::Copy(0), 0) && is(34, 0, Op::Copy(0), 18) && is(162, 0, Op::Copy(8), 18));
        assert!(is(163, 0, Op::Add, 1) && is(163, 1, Op::Copy(0), 4) && is(234, 1, Op::Copy(5), 6));
        assert!(is(235, 1, Op::Copy(6), 4) && is(255, 0, Op::Copy(8), 4) && is(255, 1, Op::Add, 1));
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    }
}

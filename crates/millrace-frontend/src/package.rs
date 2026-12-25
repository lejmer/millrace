//! Canonical, length-delimited Edition 1 source bundles.
use crate::{Workspace, format_tree};
use millrace_source::{SourceRevision, SourceSnapshot};
use sha2::{Digest, Sha256};
use std::io::{self, Write};
const HEADER: &[u8] = b"Millrace\0edition=1\0source-package=1\0";
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn put(out: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    out.write_all(
        &u32::try_from(bytes.len())
            .map_err(|_| invalid())?
            .to_le_bytes(),
    )?;
    out.write_all(bytes)
}
fn take<'a>(s: &mut &'a [u8], n: usize) -> io::Result<&'a [u8]> {
    let (a, b) = s.split_at_checked(n).ok_or_else(invalid)?;
    *s = b;
    Ok(a)
}
fn field<'a>(s: &mut &'a [u8]) -> io::Result<&'a [u8]> {
    let n = u32::from_le_bytes(take(s, 4)?.try_into().unwrap());
    take(s, n as usize)
}
fn digest(m: &[u8], src: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(HEADER);
    h.update((m.len() as u64).to_le_bytes());
    h.update(m);
    h.update(src);
    h.finalize().into()
}
impl Workspace {
    pub fn emit_package(&self, out: &mut impl Write) -> io::Result<()> {
        let index = self.index(&|| false).unwrap();
        if index.diagnostics.has_errors()
            || index.modules.len() != self.files().count()
            || index.modules.is_empty()
        {
            return Err(invalid());
        }
        out.write_all(HEADER)?;
        for m in index.modules.keys() {
            let src = format_tree(index.tree(m).unwrap());
            put(out, m.as_bytes())?;
            put(out, src.as_bytes())?;
            out.write_all(&digest(m.as_bytes(), src.as_bytes()))?;
        }
        put(out, b"")
    }
    pub fn load_package(mut bytes: &[u8]) -> io::Result<Self> {
        if take(&mut bytes, HEADER.len())? != HEADER {
            return Err(invalid());
        }
        let mut workspace = Self::default();
        let mut file = 0u32;
        let mut previous = "";
        loop {
            let name = std::str::from_utf8(field(&mut bytes)?).map_err(|_| invalid())?;
            if name.is_empty() {
                break;
            }
            if name <= previous {
                return Err(invalid());
            }
            previous = name;
            let text = field(&mut bytes)?;
            if take(&mut bytes, 32)? != digest(name.as_bytes(), text) {
                return Err(invalid());
            }
            let doc = SourceSnapshot::from_bytes(SourceRevision { file, revision: 0 }, name, text)
                .map_err(|_| invalid())?;
            workspace = workspace.update(doc).map_err(|_| invalid())?;
            let parsed = workspace.parse(file, &|| false).unwrap().unwrap();
            if parsed.diagnostics.has_errors()
                || parsed
                    .tree
                    .roots()
                    .next()
                    .unwrap()
                    .significant()
                    .map(|t| t.text())
                    .collect::<String>()
                    != format!("module{name};")
            {
                return Err(invalid());
            }
            file = file.checked_add(1).ok_or_else(invalid)?;
        }
        if file == 0
            || !bytes.is_empty()
            || workspace.index(&|| false).unwrap().diagnostics.has_errors()
        {
            return Err(invalid());
        }
        Ok(workspace)
    }
}
#[cfg(test)]
mod tests {
    use super::Workspace;
    use millrace_source::{SourceRevision, SourceSnapshot};
    #[test]
    fn round_trip() {
        let s = include_str!("../../../docs/language/examples/rebalancing.mr");
        let w = Workspace::standard()
            .update(
                SourceSnapshot::new(
                    SourceRevision {
                        file: 5,
                        revision: 3,
                    },
                    "fund",
                    s,
                )
                .unwrap(),
            )
            .unwrap();
        let mut bytes = Vec::new();
        w.emit_package(&mut bytes).unwrap();
        let w2 = Workspace::load_package(&bytes).unwrap();
        let mut next = Vec::new();
        w2.emit_package(&mut next).unwrap();
        assert_eq!(next, bytes);
        let model = |w: &Workspace| {
            w.model("research.rebalancing", "RebalancingFund", &|| false)
                .unwrap()
                .unwrap()
        };
        let a = model(&w);
        let b = model(&w2);
        let (a, b) = (a.as_ref().as_ref().unwrap(), b.as_ref().as_ref().unwrap());
        assert_eq!(a.outputs, b.outputs);
        assert_eq!(a.ir.expressions, b.ir.expressions);
        assert!(
            a.contracts
                .iter()
                .map(|c| (c.test, c.output, c.post))
                .eq(b.contracts.iter().map(|c| (c.test, c.output, c.post)))
        );
        let last = bytes.len() - 6;
        bytes[last] ^= 1;
        assert!(Workspace::load_package(&bytes).is_err());
        assert!(Workspace::load_package(&bytes[..30]).is_err());
    }
}

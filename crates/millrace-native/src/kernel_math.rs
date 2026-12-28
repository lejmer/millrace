//! LLVM via safe Rust AOT. Only operand numbers, finite IEEE bit patterns
//! and a closed operation vocabulary are emitted into generated source.
use crate::emit::fingerprint;
use millrace_execution_ir::kernel_math::{Kernel, Op, Problem};
use std::fmt::Write;

pub type Batch = fn(&[&[f64]], &mut [f64], fn(f64) -> f64) -> Result<(), (usize, usize)>;

pub struct Artifact {
    pub source: String,
    pub identity: [u8; 32],
}

pub fn generate_batch(plan: &Kernel) -> Result<Artifact, Problem> {
    if plan.nodes().len() > 1024 {
        return Err(Problem::Limit);
    }

    let mut source = format!(
        r#"
#[allow(unused_variables)]
pub fn evaluate(input:&[&[f64]],out:&mut [f64],erfc:fn(f64)->f64)->Result<(),(usize,usize)>{{
    if input.len()!={} || input.iter().any(|xs|xs.len()!=out.len()){{
        return Err((usize::MAX,usize::MAX))
    }}
    for (block,output) in out.chunks_mut(8).enumerate(){{
        let start=8*block;
        let mut fault=[usize::MAX;8];
"#,
        plan.inputs()
    );

    for i in 0..plan.inputs() {
        writeln!(
            source,
            "let v{i}:[f64;8]=std::array::from_fn(|j|input[{i}][start+j.min(output.len()-1)]);"
        )
        .unwrap();

        writeln!(source, "for j in 0..8 {{if !v{i}[j].is_finite(){{ fault[j]=0; }} }}").unwrap();
    }

    for (i, node) in plan.nodes().iter().enumerate() {
        use Op::*;

        let x = format!("v{}[j]", node.a);
        let y = format!("v{}[j]", node.b);
        let dst = plan.inputs() + i;

        let expr = match node.op {
            Constant(v) => format!("f64::from_bits({})", v.to_bits()),
            Add => format!("{x}+{y}"),
            Sub => format!("{x}-{y}"),
            Mul => format!("{x}*{y}"),
            Div => format!("{x}/{y}"),
            Neg => format!("-{x}"),
            Exp => format!("{x}.exp()"),
            Ln => format!("{x}.ln()"),
            Cos => format!("{x}.cos()"),
            Sin => format!("{x}.sin()"),
            Sqrt => format!("{x}.sqrt()"),
            Erfc => format!("erfc({x})"),
            Min => format!("if {x}>{y}{{{y}}}else{{{x}}}"),
            Max => format!("if {x}<{y}{{{y}}}else{{{x}}}"),
            Eq => format!("f64::from({x}=={y})"),
            Ne => format!("f64::from({x}!={y})"),
            Lt => format!("f64::from({x}<{y})"),
            Le => format!("f64::from({x}<={y})"),
            Gt => format!("f64::from({x}>{y})"),
            Ge => format!("f64::from({x}>={y})"),
            Indicator => x,
            Gate(yes) => format!("f64::from(({x}==1.)=={yes})"),
            Join(yes) => format!("if {x}==1.{{{y}}}else{{f64::from({})}}", !yes),
            Assert => format!("if {x}==1.{{1.}}else{{f64::NAN}}"),
        };

        let expr = if let Some(gate) = plan.guard(i) {
            format!("if v{gate}[j]==1.{{{expr}}}else{{0.}}")
        } else {
            expr
        };

        writeln!(source, "let v{dst}:[f64;8]=std::array::from_fn(|j|{expr});").unwrap();

        writeln!(
            source,
            "for j in 0..8 {{ if !v{dst}[j].is_finite() && fault[j]==usize::MAX {{ fault[j]={}; }} }}",
            i + 1
        )
        .unwrap();
    }

    writeln!(
        source,
        r#"
        if let Some(j)=fault[..output.len()].iter().position(|&x|x!=usize::MAX){{
            return Err((start+j,fault[j]))
        }}
        output.copy_from_slice(&v{}[..output.len()]);
    }}
    Ok(())
}}"#,
        plan.output()
    )
    .unwrap();

    let identity = fingerprint(&source);

    writeln!(source, "pub const IDENTITY:[u8;32]={identity:?};").unwrap();

    Ok(Artifact { source, identity })
}

/// Bind once to a trusted linked module. Output is provisional until
/// the entire call succeeds. A failure identifies the first input row.
pub struct LinkedBatch<'a> {
    plan: &'a Kernel,
    run: Batch,
}

impl<'a> LinkedBatch<'a> {
    pub fn bind(plan: &'a Kernel, identity: [u8; 32], run: Batch) -> Result<Self, Problem> {
        if generate_batch(plan)?.identity != identity {
            return Err(Problem::Shape);
        }

        Ok(Self { plan, run })
    }

    pub fn evaluate(&self, input: &[&[f64]], out: &mut [f64]) -> Result<(), (usize, Problem)> {
        (self.run)(input, out, millrace_numerics::erfc).map_err(|(row, code)| {
            let error = match code.checked_sub(1).and_then(|i| self.plan.nodes().get(i)) {
                Some(node) if matches!(node.op, Op::Assert) => Problem::Contract(node.site),
                Some(node) => Problem::Domain(node.site),
                None => Problem::Shape,
            };

            (row, error)
        })
    }
}

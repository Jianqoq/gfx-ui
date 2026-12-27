//! Compiled native SVG geometry. Parse once, interpolate numeric lanes through Motion, then
//! submit typed paths to Canvas; sampling never formats or reparses SVG/XML strings.
use crate::rendering::backend::{
    RENDER_TOLERANCE,
    kurbo::{BezPath, ParamCurveArclen, Point, Shape},
};
use gfx_motion::{
    complex::{Complex, Token},
    interpolate::mix_number,
};
use std::rc::Rc;

mod animation;

#[derive(Clone, Copy)]
enum Op {
    Move(usize),
    Line(usize),
    Quad(usize),
    Cubic(usize),
    Close,
}
struct Program {
    ops: Vec<Op>,
    numbers: Vec<f64>,
    path: BezPath,
    length: f64,
    bounds: crate::rendering::backend::kurbo::Rect,
}

/// SVG geometry normalized once into the native renderer's absolute Bezier representation.
/// Arc and shorthand expansion belongs to this configuration boundary. Morphing follows Motion's
/// numeric-template rules on that representation, keeping f64 until native geometry is committed.
#[derive(Clone)]
pub struct SvgPathData(Rc<Program>);
impl SvgPathData {
    pub fn parse(source: &str) -> anyhow::Result<Self> {
        Self::from_path(
            BezPath::from_svg(source).map_err(|e| anyhow::anyhow!("invalid SVG path: {e}"))?,
        )
    }
    pub fn from_path(path: BezPath) -> anyhow::Result<Self> {
        let normalized = Complex::parse(path.to_svg())?;
        let mut numbers = Vec::new();
        let mut ops = Vec::new();
        for (literal, token) in normalized.parts() {
            for command in literal
                .chars()
                .filter(|c| !c.is_ascii_whitespace() && *c != ',')
            {
                let start = numbers.len();
                ops.push(match command {
                    'M' => Op::Move(start),
                    'L' => Op::Line(start),
                    'Q' => Op::Quad(start),
                    'C' => Op::Cubic(start),
                    'Z' => Op::Close,
                    _ => anyhow::bail!("invalid normalized SVG command: {command}"),
                });
            }
            if let Some(token) = token {
                let Token::Number(value) = token else {
                    anyhow::bail!("SVG geometry requires numeric coordinates");
                };
                numbers.push(*value);
            }
        }
        let mut checked = BezPath::with_capacity(ops.len());
        let length = build(&ops, &numbers, &mut checked)?;
        Ok(Self(Rc::new(Program {
            ops,
            numbers,
            bounds: checked.bounding_box(),
            path: checked,
            length,
        })))
    }
    pub fn path(&self) -> &BezPath {
        &self.0.path
    }
    pub fn length(&self) -> f64 {
        self.0.length
    }
    pub fn bounds(&self) -> crate::rendering::backend::kurbo::Rect {
        self.0.bounds
    }
    /// Resolve a leaf's transform against the compiled tight fill bounds.
    pub fn transform(
        &self,
        transform: gfx_motion::svg::Transform,
    ) -> anyhow::Result<peniko::kurbo::Affine> {
        leaf_transform(transform, self.0.bounds)
    }
}

/// A prepared morph in native Bezier coordinates. As in Motion's complex mixer, the target
/// supplies command syntax; extra source numbers may be discarded, while too few switch discretely.
pub struct SvgPathMorph {
    from: SvgPathData,
    to: SvgPathData,
}
impl SvgPathMorph {
    pub fn new(from: SvgPathData, to: SvgPathData) -> Self {
        Self { from, to }
    }
    /// Prepare both publication buffers before registering a frame callback.
    pub fn buffer(&self) -> SvgPathBuffer {
        let numbers = self.from.0.numbers.len().max(self.to.0.numbers.len());
        let commands = self.from.0.ops.len().max(self.to.0.ops.len());
        let make = || Sample {
            numbers: Vec::with_capacity(numbers),
            path: BezPath::with_capacity(commands),
            length: 0.0,
            bounds: Default::default(),
        };
        let mut buffer = SvgPathBuffer {
            current: make(),
            scratch: make(),
        };
        buffer
            .current
            .numbers
            .extend_from_slice(&self.from.0.numbers);
        for element in self.from.0.path.iter() {
            buffer.current.path.push(element);
        }
        buffer.current.length = self.from.0.length;
        buffer.current.bounds = self.from.0.bounds;
        buffer
    }
    /// Validate a complete candidate before swapping the published geometry. Failed samples leave
    /// path and length unchanged. A buffer returned by this plan allocates no sampling storage.
    pub fn sample_into(&self, progress: f64, buffer: &mut SvgPathBuffer) -> anyhow::Result<()> {
        anyhow::ensure!(progress.is_finite(), "SVG morph progress must be finite");
        let compatible = self.from.0.numbers.len() >= self.to.0.numbers.len();
        let source = if compatible || progress > 0.0 {
            &self.to.0
        } else {
            &self.from.0
        };
        let candidate = &mut buffer.scratch;
        candidate.numbers.resize(source.numbers.len(), 0.0);
        for (i, value) in candidate.numbers.iter_mut().enumerate() {
            *value = if compatible {
                mix_number(self.from.0.numbers[i], source.numbers[i], progress)
            } else {
                source.numbers[i]
            };
        }
        candidate.length = build(&source.ops, &candidate.numbers, &mut candidate.path)?;
        candidate.bounds = candidate.path.bounding_box();
        std::mem::swap(&mut buffer.current, &mut buffer.scratch);
        Ok(())
    }
}
struct Sample {
    numbers: Vec<f64>,
    path: BezPath,
    length: f64,
    bounds: crate::rendering::backend::kurbo::Rect,
}
/// Last accepted native path, backed by reusable candidate/publication storage.
pub struct SvgPathBuffer {
    current: Sample,
    scratch: Sample,
}
impl SvgPathBuffer {
    pub fn path(&self) -> &BezPath {
        &self.current.path
    }
    pub fn length(&self) -> f64 {
        self.current.length
    }
    pub fn bounds(&self) -> crate::rendering::backend::kurbo::Rect {
        self.current.bounds
    }
    /// Morph publication updates fill bounds atomically with path and length.
    pub fn transform(
        &self,
        transform: gfx_motion::svg::Transform,
    ) -> anyhow::Result<peniko::kurbo::Affine> {
        leaf_transform(transform, self.current.bounds)
    }
}

fn build(ops: &[Op], numbers: &[f64], path: &mut BezPath) -> anyhow::Result<f64> {
    anyhow::ensure!(
        // Root cause: Canvas flattens native path coordinates into f32 before applying
        // its draw transform. Finite f64 alone would publish infinities into that buffer.
        numbers
            .iter()
            .all(|v| v.is_finite() && (*v as f32).is_finite()),
        "SVG path coordinates must fit the native finite range"
    );
    let point = |index: usize| -> anyhow::Result<Point> {
        let values = numbers
            .get(index..index + 2)
            .ok_or_else(|| anyhow::anyhow!("incomplete SVG point"))?;
        Ok(Point::new(values[0], values[1]))
    };
    path.truncate(0);
    let mut started = false;
    for &op in ops {
        match op {
            Op::Move(i) => {
                path.move_to(point(i)?);
                started = true;
            }
            _ if !started => anyhow::bail!("SVG path must start with moveto"),
            Op::Line(i) => path.line_to(point(i)?),
            Op::Quad(i) => path.quad_to(point(i)?, point(i + 2)?),
            Op::Cubic(i) => path.curve_to(point(i)?, point(i + 2)?, point(i + 4)?),
            Op::Close => path.close_path(),
        }
    }
    let bounds = path.bounding_box();
    let length = path
        .segments()
        .map(|segment| segment.arclen(RENDER_TOLERANCE))
        .sum::<f64>();
    anyhow::ensure!(
        length.is_finite()
            && [bounds.x0, bounds.y0, bounds.x1, bounds.y1]
                .into_iter()
                .all(f64::is_finite),
        "SVG geometry exceeds the native finite range"
    );
    Ok(length)
}

#[cfg(test)]
mod tests;

fn leaf_transform(
    transform: gfx_motion::svg::Transform,
    bounds: peniko::kurbo::Rect,
) -> anyhow::Result<peniko::kurbo::Affine> {
    let matrix = transform.matrix([bounds.x0, bounds.y0, bounds.x1, bounds.y1])?;
    anyhow::ensure!(
        matrix.into_iter().all(|value| (value as f32).is_finite()),
        "SVG transform exceeds the native finite range"
    );
    Ok(peniko::kurbo::Affine::new(matrix))
}

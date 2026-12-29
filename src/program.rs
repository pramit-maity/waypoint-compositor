//! Construct both programmable GPU stages in Rust. Naga checks the typed IR
//! before wgpu lowers it for each native backend.
use naga::{BinaryOperator as B, Expression as E, VectorSize::*, *};
use std::cell::RefCell;
type X = Handle<E>;
type T = Handle<Type>;
const S: Span = Span::UNDEFINED;
fn loc(i: u32) -> Binding {
    Binding::Location {
        location: i,
        interpolation: Some(Interpolation::Perspective),
        sampling: None,
        blend_src: None,
    }
}
fn ty(m: &mut Module, inner: TypeInner) -> T {
    m.types.insert(Type { name: None, inner }, S)
}
fn resource(m: &mut Module, binding: u32, t: T) -> Handle<GlobalVariable> {
    m.global_variables.append(
        GlobalVariable {
            name: None,
            space: AddressSpace::Handle,
            binding: Some(ResourceBinding { group: 0, binding }),
            ty: t,
            init: None,
        },
        S,
    )
}
#[derive(Default)]
struct Code(RefCell<Function>);
impl Code {
    fn expr(&self, e: E) -> X {
        let f = &mut *self.0.borrow_mut();
        let emit = !e.needs_pre_emit();
        let i = f.expressions.len();
        let h = f.expressions.append(e, S);
        if emit {
            f.body.push(Statement::Emit(f.expressions.range_from(i)), S)
        }
        h
    }
    fn args<const N: usize>(&self, types: [T; N]) -> [X; N] {
        std::array::from_fn(|i| {
            self.0.borrow_mut().arguments.push(FunctionArgument {
                name: None,
                ty: types[i],
                binding: Some(loc(i as u32)),
            });
            self.expr(E::FunctionArgument(i as u32))
        })
    }
    fn bin(&self, op: B, left: X, right: X) -> X {
        self.expr(E::Binary { op, left, right })
    }
    fn mul(&self, a: X, b: X) -> X {
        self.bin(B::Multiply, a, b)
    }
    fn finish(
        self,
        m: &mut Module,
        stage: ShaderStage,
        ty: T,
        binding: Option<Binding>,
        result: X,
    ) {
        let mut f = self.0.into_inner();
        f.result = Some(FunctionResult { ty, binding });
        f.body.push(
            Statement::Return {
                value: Some(result),
            },
            S,
        );
        m.entry_points.push(EntryPoint {
            name: if stage == ShaderStage::Vertex {
                "vs"
            } else {
                "fs"
            }
            .into(),
            stage,
            early_depth_test: None,
            workgroup_size: [0; 3],
            workgroup_size_overrides: None,
            function: f,
        })
    }
}
pub(super) fn build() -> crate::Result<Module> {
    let mut m = Module::default();
    let [v2, v4] = [Bi, Quad].map(|size| {
        ty(
            &mut m,
            TypeInner::Vector {
                size,
                scalar: Scalar::F32,
            },
        )
    });
    let varying = [v2, v4, v4];
    let mut members = vec![StructMember {
        name: Some("clip".into()),
        ty: v4,
        binding: Some(Binding::BuiltIn(BuiltIn::Position { invariant: false })),
        offset: 0,
    }];
    for (i, &ty) in varying.iter().enumerate() {
        members.push(StructMember {
            name: Some(format!("v{i}")),
            ty,
            binding: Some(loc(i as u32)),
            offset: 16 * (i as u32 + 1),
        })
    }
    let output = ty(&mut m, TypeInner::Struct { members, span: 64 });
    let vs = Code::default();
    let [p, uv, color, limits] = vs.args([v4, v2, v4, v4]);
    let result = vs.expr(E::Compose {
        ty: output,
        components: vec![p, uv, color, limits],
    });
    vs.finish(&mut m, ShaderStage::Vertex, output, None, result);
    let image = ty(
        &mut m,
        TypeInner::Image {
            dim: ImageDimension::D2,
            arrayed: false,
            class: ImageClass::Sampled {
                kind: ScalarKind::Float,
                multi: false,
            },
        },
    );
    let sampler = ty(&mut m, TypeInner::Sampler { comparison: false });
    let fs = Code::default();
    let [uv, color, limits] = fs.args(varying);
    use SwizzleComponent::*;
    let lo = fs.expr(E::Swizzle {
        size: Bi,
        vector: limits,
        pattern: [X, Y, Z, W],
    });
    let hi = fs.expr(E::Swizzle {
        size: Bi,
        vector: limits,
        pattern: [Z, W, X, Y],
    });
    let uv = fs.expr(E::Math {
        fun: MathFunction::Clamp,
        arg: uv,
        arg1: Some(lo),
        arg2: Some(hi),
        arg3: None,
    });
    let image = fs.expr(E::GlobalVariable(resource(&mut m, 0, image)));
    let sampler = fs.expr(E::GlobalVariable(resource(&mut m, 1, sampler)));
    let tex = fs.expr(E::ImageSample {
        image,
        sampler,
        gather: None,
        coordinate: uv,
        array_index: None,
        offset: None,
        level: SampleLevel::Auto,
        depth_ref: None,
        clamp_to_edge: false,
    });
    let base = fs.mul(color, tex);
    fs.finish(&mut m, ShaderStage::Fragment, v4, Some(loc(0)), base);
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&m)
    .map_err(|e| format!("shader IR invalid: {e:?}"))?;
    Ok(m)
}
#[test]
fn typed_shader() {
    build().unwrap();
}

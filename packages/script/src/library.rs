use std::sync::OnceLock;

use rquickjs::module::{Declared, WriteOptions};
use rquickjs::{Context, Ctx, Error, Module, Result, Runtime, Value};

const COMPILER_STACK: usize = 4 * 1024 * 1024;

pub(crate) struct Library {
    name: &'static str,
    source: Source,
    compiled: OnceLock<Vec<u8>>,
}

enum Source {
    Pirap(&'static [&'static str]),
    Bundled(&'static str),
    Table(&'static str),
}

impl Source {
    const fn of(file: &str, content: &'static str) -> Self {
        match file.as_bytes() {
            [.., b'j', b's', b'o', b'n'] => Self::Table(content),
            _ => Self::Bundled(content),
        }
    }
}

macro_rules! bundled {
    ($($name:literal: $file:literal,)+) => {
        static BUNDLED: [Library; [$($name),+].len()] = [$(Library {
            name: $name,
            source: Source::of(
                $file,
                include_str!(concat!("../libraries/", $name, "/", $file)),
            ),
            compiled: OnceLock::new(),
        }),+];
    };
}

bundled! {
    "ajv": "ajv.min.js",
    "chai": "chai.js",
    "chai-postman": "index.js",
    "crypto-js": "crypto-js.js",
    "handlebars": "handlebars.min.js",
    "lodash": "lodash.min.js",
    "lodash3": "index.js",
    "mime-db": "table.json",
    "mime-format": "table.json",
    "moment": "moment.min.js",
}

pub(crate) static PM: Library = Library {
    name: "pm",
    source: Source::Pirap(&[
        include_str!("js/base.js"),
        include_str!("js/show.js"),
        include_str!("js/list.js"),
        include_str!("js/url.js"),
        include_str!("js/request.js"),
        include_str!("js/cookies.js"),
        include_str!("js/response.js"),
        include_str!("js/variables.js"),
        include_str!("js/schema.js"),
        include_str!("js/library.js"),
        include_str!("js/intl.js"),
        include_str!("js/timers.js"),
        include_str!("js/tests.js"),
        include_str!("js/send.js"),
        include_str!("js/web.js"),
        include_str!("js/vault.js"),
        include_str!("js/visualizer.js"),
        include_str!("js/require.js"),
        include_str!("js/pm.js"),
        include_str!("js/legacy.js"),
        include_str!("js/start.js"),
    ]),
    compiled: OnceLock::new(),
};

pub(crate) fn bundled(name: &str) -> Option<&'static Library> {
    BUNDLED.iter().find(|library| library.name == name)
}

impl Library {
    pub(crate) fn load<'js>(&'static self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        let compiled = self.compiled()?;
        // SAFETY: the bytes come from `Module::write` of this very build of QuickJS and live as
        // long as the process, so the engine may point into them.
        let module: Module<'js, Declared> = unsafe { Module::load(ctx.clone(), compiled)? };
        let (module, evaluated) = module.eval()?;
        evaluated.result::<()>().transpose()?;
        module.get("default")
    }

    fn compiled(&'static self) -> Result<&'static [u8]> {
        if let Some(compiled) = self.compiled.get() {
            return Ok(compiled);
        }
        let compiled = self.compile()?;
        Ok(self.compiled.get_or_init(|| compiled))
    }

    fn compile(&self) -> Result<Vec<u8>> {
        let runtime = Runtime::new()?;
        runtime.set_max_stack_size(COMPILER_STACK);
        Context::full(&runtime)?.with(|ctx| {
            let module = Module::declare(ctx.clone(), format!("pirap:{}", self.name), self.code());
            let written = module.and_then(|module| {
                module.write(WriteOptions {
                    strip_source: true,
                    ..WriteOptions::default()
                })
            });
            written.inspect_err(|error| {
                if matches!(error, Error::Exception) {
                    ctx.catch();
                }
            })
        })
    }

    fn code(&self) -> String {
        match &self.source {
            Source::Pirap(parts) => format!(
                "export default function (native, facts, answer) {{\n{}\n}}",
                parts.concat()
            ),
            Source::Table(json) => format!("export default {json};"),
            Source::Bundled(code) => format!(
                "const module = {{ exports: {{}} }};\n\
                 const refuse = (name) => {{ throw new Error(`Cannot find module '${{name}}'`); }};\n\
                 (function (module, exports, require, global, define, Buffer) {{\n{code}\n}})\
                 .call(globalThis, module, module.exports, refuse, globalThis);\n\
                 export default module.exports;"
            ),
        }
    }
}

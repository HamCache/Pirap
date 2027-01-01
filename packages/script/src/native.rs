use std::fmt::Write as _;
use std::rc::Rc;

use encoding_rs::{Encoding, UTF_8};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use pirap_application::ports::{
    LineKind, NextRequest, PackageCall, ScriptFault, ScriptValue, TestVerdict, VaultCall,
    VaultRefusal, VaultUse,
};
use pirap_domain::{Level, SecretValue};
use rquickjs::function::Opt;
use rquickjs::{Class, Ctx, Exception, Function, IntoJs, Object, Result, TypedArray, Value};
use url::Url;

use crate::answers::HeldAnswer;
use crate::engine::{LONGEST_TEXT, State};
use crate::place::Place;
use crate::{library, packages, visualizer};

const LEVELS: [Level; 4] = [
    Level::Run,
    Level::Environment,
    Level::Collection,
    Level::Global,
];
const KINDS: [LineKind; 4] = [
    LineKind::Log,
    LineKind::Info,
    LineKind::Warn,
    LineKind::Error,
];
const PASSED: u8 = 0;
const SKIPPED: u8 = 1;

pub(crate) fn functions<'js>(ctx: &Ctx<'js>, state: &Rc<State>) -> Result<Object<'js>> {
    let native = Object::new(ctx.clone())?;
    let give = |name: &str, function: Result<Function<'js>>| native.set(name, function?);

    native.set("mostPrinted", LONGEST_TEXT)?;

    let with = Rc::clone(state);
    give(
        "now",
        Function::new(ctx.clone(), move || with.milliseconds()),
    )?;

    let with = Rc::clone(state);
    give(
        "print",
        Function::new(
            ctx.clone(),
            move |kind: usize, text: String, stack: String| {
                let kind = KINDS.get(kind).copied().unwrap_or(LineKind::Log);
                with.print(kind, text, line_in(&stack));
            },
        ),
    )?;

    let with = Rc::clone(state);
    give(
        "fail",
        Function::new(ctx.clone(), move |reason: String, stack: String| {
            with.fail(reason, Place::in_stack(&stack));
        }),
    )?;

    let with = Rc::clone(state);
    give(
        "unsupported",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, name: String, stack: String| -> Result<()> {
                let message = format!("{name} is not supported");
                with.finish_with(ScriptFault::NotSupported(name), Place::in_stack(&stack));
                Err(Exception::throw_internal(&ctx, &message))
            },
        ),
    )?;

    let with = Rc::clone(state);
    give(
        "vault",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>,
                  action: String,
                  name: String,
                  value: Option<String>,
                  stack: String|
                  -> Result<Option<String>> {
                let wanted = match (action.as_str(), value) {
                    ("set", Some(value)) => VaultUse::Write(SecretValue::new(value)),
                    ("unset", _) => VaultUse::Delete,
                    _ => VaultUse::Read,
                };
                let place = Place::in_stack(&stack);
                let call = VaultCall {
                    name,
                    wanted,
                    line: place.map(|place| place.line),
                };
                match with.use_the_vault(call, place) {
                    Ok(value) => Ok(value.map(|value| value.expose().to_owned())),
                    Err(VaultRefusal::Failed(why)) => Err(Exception::throw_message(&ctx, &why)),
                    Err(VaultRefusal::NotAllowed | VaultRefusal::Stopped) => {
                        Err(Exception::throw_internal(&ctx, "the script ends here"))
                    }
                }
            },
        ),
    )?;

    visualizer::give(ctx, &native, state)?;

    let with = Rc::clone(state);
    give(
        "package",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, typed: String, stack: String| -> Result<String> {
                let place = Place::in_stack(&stack);
                let line = place.map(|place| place.line);
                match with.use_a_package(&ctx, PackageCall { typed, line }, place) {
                    Some(package) => packages::start_of(&ctx, &with, &package),
                    None => Err(Exception::throw_internal(&ctx, "the script ends here")),
                }
            },
        ),
    )?;

    let with = Rc::clone(state);
    give(
        "resolveInPackage",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, base: String, wanted: String| {
                packages::resolve(&ctx, &with, &base, &wanted)
            },
        ),
    )?;

    let with = Rc::clone(state);
    give(
        "packageModule",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, name: String| {
            packages::module(&ctx, &with, &name)
        }),
    )?;

    let with = Rc::clone(state);
    give(
        "runPackageModule",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, name: String, run: Function<'js>| {
                packages::run_module(&ctx, &with, &name, run)
            },
        ),
    )?;

    let with = Rc::clone(state);
    give(
        "change",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>,
                  level: usize,
                  name: String,
                  value: Option<String>,
                  is_json: bool| {
                let Some(&level) = LEVELS.get(level) else {
                    return;
                };
                let value = value.map(|text| match is_json {
                    true => ScriptValue::Json(text),
                    false => ScriptValue::Text(text),
                });
                with.change(&ctx, level, name, value);
            },
        ),
    )?;

    let with = Rc::clone(state);
    give(
        "test",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>,
                  at: u32,
                  name: String,
                  verdict: u8,
                  reason: String,
                  stack: String| {
                let verdict = match verdict {
                    PASSED => TestVerdict::Passed,
                    SKIPPED => TestVerdict::Skipped,
                    _ => TestVerdict::Failed {
                        reason,
                        line: line_in(&stack),
                    },
                };
                with.test(&ctx, at, name, verdict);
            },
        ),
    )?;

    let with = Rc::clone(state);
    give(
        "next",
        Function::new(ctx.clone(), move |name: Option<String>| {
            with.record(|record| {
                record.next = Some(name.map_or(NextRequest::End, NextRequest::Named));
            });
        }),
    )?;

    let with = Rc::clone(state);
    give(
        "skip",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>| -> Result<()> {
            with.record(|record| record.skips_request = true);
            with.end_quietly();
            Err(Exception::throw_internal(&ctx, "the request is skipped"))
        }),
    )?;

    let with = Rc::clone(state);
    give(
        "send",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, id: u32, parts: String| {
            with.send(&ctx, id, &parts)
        }),
    )?;

    give(
        "text",
        Function::new(
            ctx.clone(),
            |ctx: Ctx<'js>, held: Class<'js, HeldAnswer>, charset: String| -> Result<String> {
                let answer = held
                    .borrow()
                    .answer()
                    .ok_or_else(|| Exception::throw_message(&ctx, "there is no such answer"))?;
                if answer.is_body_cut {
                    let kept = answer.body.len();
                    let message =
                        format!("the answer is longer than the {kept} bytes that were kept");
                    return Err(Exception::throw_range(&ctx, &message));
                }
                let encoding = Encoding::for_label(charset.as_bytes()).unwrap_or(UTF_8);
                let (text, _) = encoding.decode_without_bom_handling(&answer.body);
                Ok(text.into_owned())
            },
        ),
    )?;

    let with = Rc::clone(state);
    give(
        "cookies",
        Function::new(ctx.clone(), move |url: String| {
            let header = with.cookies()?.header_for(&url)?;
            Some(header.expose().to_owned())
        }),
    )?;

    let with = Rc::clone(state);
    give(
        "takeCookie",
        Function::new(ctx.clone(), move |url: String, line: String| {
            if let Some(cookies) = with.cookies() {
                cookies.take(&url, &[line]);
            }
        }),
    )?;

    give(
        "load",
        Function::new(ctx.clone(), |ctx: Ctx<'js>, name: String| {
            library::bundled(&name)
                .ok_or_else(|| Exception::throw_message(&ctx, "there is no such library"))?
                .load(&ctx)
        }),
    )?;
    give(
        "random",
        Function::new(ctx.clone(), |ctx: Ctx<'js>, count: usize| {
            TypedArray::<u8>::new(ctx.clone(), random(&ctx, count)?)
        }),
    )?;
    give("uuid", Function::new(ctx.clone(), uuid))?;
    give(
        "encode",
        Function::new(ctx.clone(), |ctx: Ctx<'js>, text: String| {
            TypedArray::<u8>::new(ctx, text.into_bytes())
        }),
    )?;
    give(
        "encoding",
        Function::new(ctx.clone(), |label: String| {
            Encoding::for_label(label.as_bytes()).map(Encoding::name)
        }),
    )?;
    give("decode", Function::new(ctx.clone(), decode))?;
    give(
        "readForm",
        Function::new(ctx.clone(), |form: String| {
            let pairs: Vec<_> = url::form_urlencoded::parse(form.as_bytes()).collect();
            serde_json::json!(pairs).to_string()
        }),
    )?;
    give(
        "writeForm",
        Function::new(ctx.clone(), |pairs: String| {
            let pairs: Vec<(String, String)> = serde_json::from_str(&pairs).unwrap_or_default();
            url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(pairs)
                .finish()
        }),
    )?;
    give(
        "url",
        Function::new(ctx.clone(), |url: String, base: Opt<Option<String>>| {
            let base = base
                .0
                .flatten()
                .map(|base| Url::parse(&base))
                .transpose()
                .ok()?;
            let url = Url::options().base_url(base.as_ref()).parse(&url).ok()?;
            Some(UrlParts(url))
        }),
    )?;
    give(
        "changeUrl",
        Function::new(ctx.clone(), |href: String, part: String, value: String| {
            change_url(&href, &part, &value).map(UrlParts)
        }),
    )?;
    give(
        "zoneName",
        Function::new(ctx.clone(), |typed: Option<String>| zone_name(typed)),
    )?;
    give(
        "zoneOffset",
        Function::new(ctx.clone(), |zone: String, milliseconds: f64| {
            zone_offset(&zone, milliseconds)
        }),
    )?;
    Ok(native)
}

fn zone_name(typed: Option<String>) -> Option<String> {
    let zone = match typed {
        Some(typed) => TimeZone::get(&typed).ok()?,
        None => TimeZone::system(),
    };
    match zone.iana_name() {
        Some("GMT" | "Etc/UTC" | "Etc/GMT") | None => Some("UTC".to_owned()),
        Some(name) => Some(name.to_owned()),
    }
}

fn zone_offset(zone: &str, milliseconds: f64) -> Option<i32> {
    let moment = Timestamp::from_millisecond(milliseconds as i64).ok()?;
    Some(TimeZone::get(zone).ok()?.to_offset(moment).seconds())
}

fn line_in(stack: &str) -> Option<u32> {
    Place::in_stack(stack).map(|place| place.line)
}

fn random(ctx: &Ctx<'_>, count: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![0; count.min(1 << 20)];
    getrandom::fill(&mut bytes)
        .map_err(|_| Exception::throw_message(ctx, "no random numbers from the system"))?;
    Ok(bytes)
}

fn uuid(ctx: Ctx<'_>) -> Result<String> {
    let mut bytes = random(&ctx, 16)?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let mut text = String::with_capacity(36);
    for (at, byte) in bytes.iter().enumerate() {
        if matches!(at, 4 | 6 | 8 | 10) {
            text.push('-');
        }
        let _ = write!(text, "{byte:02x}");
    }
    Ok(text)
}

fn decode(
    bytes: TypedArray<'_, u8>,
    label: String,
    is_fatal: bool,
    keeps_mark: bool,
) -> Option<String> {
    let encoding = Encoding::for_label(label.as_bytes())?;
    let raw = bytes.as_raw()?;
    // SAFETY: `bytes` keeps the array alive, no script runs while this function reads it, and
    // the slice does not leave this function.
    let bytes = unsafe { raw.as_ref() };
    let bytes = match Encoding::for_bom(bytes) {
        Some((marked, length)) if !keeps_mark && marked == encoding => &bytes[length..],
        _ => bytes,
    };
    if is_fatal {
        encoding
            .decode_without_bom_handling_and_without_replacement(bytes)
            .map(|text| text.into_owned())
    } else {
        Some(encoding.decode_without_bom_handling(bytes).0.into_owned())
    }
}

fn change_url(href: &str, part: &str, value: &str) -> Option<Url> {
    use url::quirks;
    let mut url = Url::parse(href).ok()?;
    match part {
        "hash" => quirks::set_hash(&mut url, value),
        "host" => quirks::set_host(&mut url, value).ok()?,
        "hostname" => quirks::set_hostname(&mut url, value).ok()?,
        "href" => return Url::parse(value).ok(),
        "password" => quirks::set_password(&mut url, value).ok()?,
        "pathname" => quirks::set_pathname(&mut url, value),
        "port" => quirks::set_port(&mut url, value).ok()?,
        "protocol" => quirks::set_protocol(&mut url, value).ok()?,
        "search" => quirks::set_search(&mut url, value),
        "username" => quirks::set_username(&mut url, value).ok()?,
        _ => return None,
    }
    Some(url)
}

struct UrlParts(Url);

impl<'js> IntoJs<'js> for UrlParts {
    fn into_js(self, ctx: &Ctx<'js>) -> Result<Value<'js>> {
        use url::quirks;
        let url = &self.0;
        let parts = Object::new(ctx.clone())?;
        parts.set("hash", quirks::hash(url))?;
        parts.set("host", quirks::host(url))?;
        parts.set("hostname", quirks::hostname(url))?;
        parts.set("href", quirks::href(url))?;
        parts.set("origin", quirks::origin(url))?;
        parts.set("password", quirks::password(url))?;
        parts.set("pathname", quirks::pathname(url))?;
        parts.set("port", quirks::port(url))?;
        parts.set("protocol", quirks::protocol(url))?;
        parts.set("search", quirks::search(url))?;
        parts.set("username", quirks::username(url))?;
        Ok(parts.into_value())
    }
}

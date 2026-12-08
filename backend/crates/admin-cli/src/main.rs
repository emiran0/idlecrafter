//! `admin-cli`: the operator's tool (SECURITY §6, D46, D47). Run it on the host with the API's
//! environment (`DATABASE_URL`, `CONTENT_DIR`, …); it serves nothing and is never reachable
//! over HTTP. Every write needs `--reason`, is audited, and is a dry run unless `--yes`.
//!
//! ```text
//! admin-cli user show <user>
//! admin-cli sessions revoke <user> --reason "…" [--yes]
//! admin-cli sanction add <user> ban|mute|market-freeze [--for 7d | --until <RFC 3339>] --reason "…" [--yes]
//! admin-cli sanction lift <user> ban|mute|market-freeze --reason "…" [--yes]
//! admin-cli sanction list <user>
//! admin-cli reports list [--status open|closed] [--limit N] [--after <report id>]
//! admin-cli reports show <report id>
//! admin-cli reports close <message id> --resolution dismissed|message-deleted|sanctioned --reason "…" [--yes]
//! admin-cli grant  <user> [--gold N] [--item key=qty]… [--instance key:tier:level]… --reason "…" [--yes]
//! admin-cli revoke <user> [--gold N] [--item key=qty]… [--instance key:tier:level]… --reason "…" [--yes]
//! admin-cli trade show <trade id>
//! admin-cli trade reverse <trade id> --reason "…" [--yes]
//! admin-cli mail test <address> --reason "…"
//! ```
//! `<user>` is a username or a user id. The operator name is `--operator`, else
//! `$ADMIN_OPERATOR`, else `$USER`.

use std::process::ExitCode;

use api::admin::{self, Operator, ReportResolution};
use api::core::config::Config;
use api::core::error::ApiError;
use api::core::state::AppState;
use db::sanctions::Kind;
use domain::actions::admin::Adjustment;
use domain::actions::market::InstanceSnapshot;
use domain::{ContentKey, Gold};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const USAGE: &str = "usage: admin-cli [--operator NAME] <command> … (see `admin-cli help`)";

const HELP: &str = "\
admin-cli user show <user>
admin-cli sessions revoke <user> --reason TEXT [--yes]
admin-cli sanction add <user> ban|mute|market-freeze [--for 30m|12h|7d | --until RFC3339] --reason TEXT [--yes]
admin-cli sanction lift <user> ban|mute|market-freeze --reason TEXT [--yes]
admin-cli sanction list <user>
admin-cli reports list [--status open|closed] [--limit N] [--after REPORT_ID]
admin-cli reports show <report id>
admin-cli reports close <message id> --resolution dismissed|message-deleted|sanctioned --reason TEXT [--yes]
admin-cli grant  <user> [--gold N] [--item KEY=QTY]... [--instance KEY:TIER:LEVEL]... --reason TEXT [--yes]
admin-cli revoke <user> [--gold N] [--item KEY=QTY]... [--instance KEY:TIER:LEVEL]... --reason TEXT [--yes]
admin-cli trade show <trade id>
admin-cli trade reverse <trade id> --reason TEXT [--yes]
admin-cli mail test <address> --reason TEXT

<user> is a username or a user id. Writes are dry runs (rolled back) unless --yes.
The operator name is --operator, else $ADMIN_OPERATOR, else $USER.
Needs the API's environment: DATABASE_URL, CONTENT_DIR, PUBLIC_BASE_URL, ASSET_BASE_URL, IP_HASH_SECRET.";

/// Parsed command line: positional words and `--flag value` options (`--yes` takes none).
#[derive(Debug, Default)]
struct Args {
    words: Vec<String>,
    yes: bool,
    operator: Option<String>,
    reason: Option<String>,
    duration: Option<String>,
    until: Option<String>,
    gold: Option<String>,
    items: Vec<String>,
    instances: Vec<String>,
    status: Option<String>,
    limit: Option<String>,
    after: Option<String>,
    resolution: Option<String>,
}

fn parse_args(raw: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut a = Args::default();
    let mut it = raw.into_iter();
    while let Some(w) = it.next() {
        if w == "--yes" || w == "-y" {
            a.yes = true;
            continue;
        }
        let Some(flag) = w.strip_prefix("--") else {
            a.words.push(w);
            continue;
        };
        let v = it.next().ok_or(format!("--{flag} needs a value"))?;
        match flag {
            "operator" => a.operator = Some(v),
            "reason" => a.reason = Some(v),
            "for" => a.duration = Some(v),
            "until" => a.until = Some(v),
            "gold" => a.gold = Some(v),
            "item" => a.items.push(v),
            "instance" => a.instances.push(v),
            "status" => a.status = Some(v),
            "limit" => a.limit = Some(v),
            "after" => a.after = Some(v),
            "resolution" => a.resolution = Some(v),
            other => return Err(format!("unknown flag --{other}")),
        }
    }
    Ok(a)
}

/// `30m`, `12h`, `7d`.
fn parse_duration(s: &str) -> Result<Duration, String> {
    let bad = || format!("bad duration {s:?}: use e.g. 30m, 12h or 7d");
    let (n, unit) = s.split_at(s.len().saturating_sub(1));
    let n: i64 = n.parse().map_err(|_| bad())?;
    if n <= 0 {
        return Err(bad());
    }
    match unit {
        "m" => Ok(Duration::minutes(n)),
        "h" => Ok(Duration::hours(n)),
        "d" => Ok(Duration::days(n)),
        _ => Err(bad()),
    }
}

fn parse_time(s: &str) -> Result<OffsetDateTime, String> {
    OffsetDateTime::parse(s, &Rfc3339).map_err(|e| format!("bad time {s:?} (RFC 3339): {e}"))
}

fn parse_kind(s: &str) -> Result<Kind, String> {
    Kind::parse(&s.replace('-', "_")).ok_or(format!(
        "unknown sanction {s:?}: ban, mute or market-freeze"
    ))
}

fn parse_key(s: &str) -> Result<ContentKey, String> {
    ContentKey::new(s).map_err(|e| format!("bad content key {s:?}: {e}"))
}

/// `--gold`, `--item key=qty`, `--instance key:tier:level` into one side of an adjustment.
fn parse_goods(a: &Args) -> Result<(Gold, domain::QtyMap, Vec<InstanceSnapshot>), String> {
    let gold = match &a.gold {
        Some(g) => Gold::new(g.parse().map_err(|_| format!("bad --gold {g:?}"))?)
            .map_err(|e| format!("--gold: {e}"))?,
        None => Gold::ZERO,
    };
    let mut items = domain::QtyMap::new();
    for it in &a.items {
        let (k, q) = it
            .split_once('=')
            .ok_or(format!("--item {it:?}: use KEY=QTY"))?;
        let q: u64 = q
            .parse()
            .map_err(|_| format!("--item {it:?}: bad quantity"))?;
        if q == 0 {
            return Err(format!("--item {it:?}: quantity must be positive"));
        }
        let e = items.entry(parse_key(k)?).or_default();
        *e = e.checked_add(q).ok_or("--item: quantity overflow")?;
    }
    let mut instances = Vec::new();
    for it in &a.instances {
        let parts: Vec<&str> = it.split(':').collect();
        let [k, tier, level] = parts[..] else {
            return Err(format!("--instance {it:?}: use KEY:TIER:LEVEL"));
        };
        instances.push(InstanceSnapshot {
            equipment: parse_key(k)?,
            tier: tier
                .parse()
                .map_err(|_| format!("--instance {it:?}: bad tier"))?,
            upgrade_level: level
                .parse()
                .map_err(|_| format!("--instance {it:?}: bad level"))?,
        });
    }
    Ok((gold, items, instances))
}

fn operator(a: &Args) -> Result<Operator, String> {
    let name = a
        .operator
        .clone()
        .or_else(|| std::env::var("ADMIN_OPERATOR").ok())
        .or_else(|| std::env::var("USER").ok())
        .ok_or("set --operator or $ADMIN_OPERATOR")?;
    let reason = a.reason.as_deref().ok_or("this command needs --reason")?;
    Operator::new(&name, reason).map_err(|e| show_error(&e))
}

fn show_error(e: &ApiError) -> String {
    match &e.detail {
        Some(d) => format!("{} ({}): {d}", e.title, e.code),
        None => format!("{} ({})", e.title, e.code),
    }
}

fn fmt_time(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap_or_else(|_| t.to_string())
}

fn fmt_until(t: Option<OffsetDateTime>) -> String {
    t.map_or_else(|| "permanent".to_owned(), fmt_time)
}

fn word<'a>(a: &'a Args, i: usize, what: &str) -> Result<&'a str, String> {
    a.words
        .get(i)
        .map(String::as_str)
        .ok_or(format!("missing {what}\n{USAGE}"))
}

fn done(apply: bool) {
    if apply {
        println!("applied.");
    } else {
        println!("DRY RUN: nothing was changed. Re-run with --yes to apply.");
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("admin-cli: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if args.words.is_empty() || args.words[0] == "help" {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if cfg!(debug_assertions) {
        let _ = dotenvy::dotenv();
    }
    api::startup::init_cli_tracing();
    let config = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("admin-cli: configuration: {e}");
            return ExitCode::FAILURE;
        }
    };
    let state = match api::startup::build_state(config, false).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("admin-cli: {e}");
            return ExitCode::FAILURE;
        }
    };
    match run(&state, &args).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("admin-cli: {e}");
            ExitCode::FAILURE
        }
    }
}

#[allow(clippy::too_many_lines)] // one flat dispatch reads better than many tiny functions
async fn run(state: &AppState, a: &Args) -> Result<(), String> {
    let cmd: Vec<&str> = a.words.iter().map(String::as_str).take(2).collect();
    let apply = a.yes;
    let err = |e: ApiError| show_error(&e);
    match cmd[..] {
        ["user", "show"] => {
            let s = admin::user_summary(state, word(a, 2, "<user>")?)
                .await
                .map_err(err)?;
            println!("user      {} ({})", s.account.username, s.account.id);
            println!("created   {}", fmt_time(s.created_at));
            println!("verified  {}", s.email_verified);
            match &s.player {
                Some(p) => println!(
                    "player    gold {} energy {} (saved {})",
                    p.gold,
                    p.energy,
                    fmt_time(p.updated_at)
                ),
                None => println!("player    not created yet"),
            }
            println!("sessions  {} live", s.live_sessions);
            if s.active_sanctions.is_empty() {
                println!("sanctions none active");
            }
            for x in &s.active_sanctions {
                println!(
                    "sanction  {} until {} by {}: {}",
                    x.kind,
                    fmt_until(x.until),
                    x.created_by,
                    x.reason
                );
            }
        }
        ["sessions", "revoke"] => {
            let op = operator(a)?;
            let (u, n) = admin::revoke_sessions(state, &op, word(a, 2, "<user>")?, apply)
                .await
                .map_err(err)?;
            println!("{}: {n} session(s) revoked", u.username);
            done(apply);
        }
        ["sanction", "add"] => {
            let op = operator(a)?;
            let kind = parse_kind(word(a, 3, "the sanction kind")?)?;
            let until = match (&a.duration, &a.until) {
                (Some(_), Some(_)) => return Err("use --for or --until, not both".into()),
                (Some(d), None) => Some(state.clock.now() + parse_duration(d)?),
                (None, Some(t)) => Some(parse_time(t)?),
                (None, None) => None,
            };
            let (u, id) =
                admin::sanction_add(state, &op, word(a, 2, "<user>")?, kind, until, apply)
                    .await
                    .map_err(err)?;
            println!(
                "{}: {} until {} (sanction {id}){}",
                u.username,
                kind.as_str(),
                fmt_until(until),
                if kind == Kind::Ban {
                    "; every session revoked"
                } else {
                    ""
                }
            );
            done(apply);
        }
        ["sanction", "lift"] => {
            let op = operator(a)?;
            let kind = parse_kind(word(a, 3, "the sanction kind")?)?;
            let (u, n) = admin::sanction_lift(state, &op, word(a, 2, "<user>")?, kind, apply)
                .await
                .map_err(err)?;
            println!("{}: {n} {} sanction(s) lifted", u.username, kind.as_str());
            done(apply);
        }
        ["sanction", "list"] => {
            let (u, list) = admin::sanctions_of(state, word(a, 2, "<user>")?)
                .await
                .map_err(err)?;
            println!("{} ({}): {} sanction(s)", u.username, u.id, list.len());
            for x in list {
                let lifted = x.lifted_at.map_or(String::new(), |t| {
                    format!(
                        " — lifted {} by {}: {}",
                        fmt_time(t),
                        x.lifted_by.unwrap_or_default(),
                        x.lift_reason.unwrap_or_default()
                    )
                });
                println!(
                    "{} {} {} until {} by {}: {}{lifted}",
                    x.id,
                    fmt_time(x.created_at),
                    x.kind,
                    fmt_until(x.until),
                    x.created_by,
                    x.reason
                );
            }
        }
        ["reports", "list"] => {
            let status = a.status.as_deref().unwrap_or("open");
            let limit = match &a.limit {
                Some(l) => l.parse().map_err(|_| format!("bad --limit {l:?}"))?,
                None => 50,
            };
            let after = a
                .after
                .as_deref()
                .map(|id| Uuid::parse_str(id).map_err(|e| format!("--after: {e}")))
                .transpose()?;
            let rows = admin::list_reports(state, status, after, limit)
                .await
                .map_err(err)?;
            println!("{} {status} report(s)", rows.len());
            for r in rows {
                println!(
                    "{} {} msg {} by {} [{}] on {}: {:?}",
                    r.id,
                    fmt_time(r.created_at),
                    r.message_id,
                    r.reporter,
                    r.reason,
                    r.author,
                    r.body
                );
            }
        }
        ["reports", "show"] => {
            let id = Uuid::parse_str(word(a, 2, "<report id>")?).map_err(|e| e.to_string())?;
            let r = admin::report(state, id).await.map_err(err)?;
            println!(
                "report    {} ({}, {})",
                r.id,
                r.status,
                fmt_time(r.created_at)
            );
            println!("reporter  {} ({})", r.reporter, r.reporter_id);
            println!("reason    {} {:?}", r.reason, r.note.unwrap_or_default());
            println!(
                "message   {} by {} ({})",
                r.message_id, r.author, r.author_id
            );
            println!(
                "body      {:?}{}",
                r.body,
                if r.message_deleted { " [deleted]" } else { "" }
            );
            if let Some(res) = r.resolution {
                println!(
                    "closed    {res} by {} at {}",
                    r.closed_by.unwrap_or_default(),
                    r.closed_at.map_or_default(fmt_time)
                );
            }
        }
        ["reports", "close"] => {
            let op = operator(a)?;
            let msg: i64 = word(a, 2, "<message id>")?
                .parse()
                .map_err(|_| "the message id is a number")?;
            let res = a
                .resolution
                .as_deref()
                .and_then(ReportResolution::parse)
                .ok_or("--resolution dismissed|message-deleted|sanctioned")?;
            let n = admin::close_reports(state, &op, msg, res, apply)
                .await
                .map_err(err)?;
            println!("message {msg}: {n} report(s) closed as {}", res.as_str());
            done(apply);
        }
        ["grant" | "revoke", ..] => {
            let op = operator(a)?;
            let who = word(a, 1, "<user>")?;
            let (gold, items, instances) = parse_goods(a)?;
            let adjustment = if cmd[0] == "grant" {
                Adjustment {
                    gold_in: gold,
                    give: items,
                    give_instances: instances,
                    ..Adjustment::default()
                }
            } else {
                Adjustment {
                    gold_out: gold,
                    take: items,
                    take_instances: instances,
                    ..Adjustment::default()
                }
            };
            if adjustment.is_empty() {
                return Err("nothing to do: give --gold, --item or --instance".into());
            }
            let (u, events) = admin::adjust(state, &op, who, adjustment, apply)
                .await
                .map_err(err)?;
            let l = domain::Ledger::of(&events);
            println!("{}: gold {:+}", u.username, l.gold);
            for (k, q) in &l.items {
                println!("{}: {k} {q:+}", u.username);
            }
            done(apply);
        }
        ["trade", "show"] => {
            let id = Uuid::parse_str(word(a, 2, "<trade id>")?).map_err(|e| e.to_string())?;
            let t = admin::trade(state, id).await.map_err(err)?;
            println!("trade     {} at {}", t.id, fmt_time(t.created_at));
            println!("listing   {}", t.listing_id);
            println!("buyer     {}", t.buyer_id);
            println!("seller    {}", t.seller_id);
            println!(
                "goods     {} × {}{}",
                t.qty,
                t.item_key,
                t.instance.map_or_default(|i| format!(" {i}"))
            );
            println!(
                "price     {} each, fee {}, proceeds {}",
                t.unit_price, t.fee, t.proceeds
            );
            println!(
                "paid out  {}",
                t.paid_out_at.map_or("not yet".to_owned(), fmt_time)
            );
            if let Some(at) = t.reversed_at {
                println!(
                    "reversed  {} by {}",
                    fmt_time(at),
                    t.reversed_by.unwrap_or_default()
                );
            }
        }
        ["trade", "reverse"] => {
            let op = operator(a)?;
            let id = Uuid::parse_str(word(a, 2, "<trade id>")?).map_err(|e| e.to_string())?;
            let r = admin::reverse_trade(state, &op, id, apply)
                .await
                .map_err(err)?;
            println!(
                "trade {}: buyer {} refunded {} (fee {} included), seller {} returns {}; goods back to the seller",
                r.trade.id,
                r.trade.buyer_id,
                r.buyer_refund,
                r.trade.fee,
                r.trade.seller_id,
                r.seller_clawback
            );
            done(apply);
        }
        ["mail", "test"] => {
            let op = operator(a)?;
            admin::mail_test(state, &op, word(a, 2, "<address>")?)
                .await
                .map_err(err)?;
            println!("test mail handed to the configured mailer");
        }
        _ => return Err(format!("unknown command {:?}\n{USAGE}", a.words.join(" "))),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Args {
        parse_args(s.split_whitespace().map(str::to_owned)).unwrap()
    }

    #[test]
    fn flags_and_words() {
        let a = args(
            "grant bob --gold 10 --item a.b=2 --item a.b=3 --instance x.y:2:1 --yes --reason r",
        );
        assert_eq!(a.words, ["grant", "bob"]);
        assert!(a.yes);
        let (g, items, inst) = parse_goods(&a).unwrap();
        assert_eq!(g.get(), 10);
        assert_eq!(items[&parse_key("a.b").unwrap()], 5);
        assert_eq!((inst[0].tier, inst[0].upgrade_level), (2, 1));
        assert!(parse_args(["--reason".to_owned()]).is_err());
        assert!(parse_args(["--bogus".to_owned(), "x".to_owned()]).is_err());
    }

    #[test]
    fn bad_goods_are_refused() {
        for bad in [
            "--gold -1",
            "--gold x",
            "--item a.b",
            "--item a.b=0",
            "--item a.b=x",
            "--instance a.b:1",
            "--instance a.b:x:0",
        ] {
            assert!(parse_goods(&args(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn durations_and_kinds() {
        assert_eq!(parse_duration("30m").unwrap(), Duration::minutes(30));
        assert_eq!(parse_duration("12h").unwrap(), Duration::hours(12));
        assert_eq!(parse_duration("7d").unwrap(), Duration::days(7));
        for bad in ["", "d", "0d", "-1d", "7w", "x7d"] {
            assert!(parse_duration(bad).is_err(), "{bad}");
        }
        assert_eq!(parse_kind("market-freeze").unwrap(), Kind::MarketFreeze);
        assert!(parse_kind("kick").is_err());
        assert!(parse_time("2027-01-01T00:00:00Z").is_ok());
        assert!(parse_time("tomorrow").is_err());
    }
}

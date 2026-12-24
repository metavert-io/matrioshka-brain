//! The `query` tool: counts, rankings and averages over the brain's public
//! records, asked as a typed request and compiled here to parameterised SQL
//! over a fixed list of views (migration 9006). The model never writes SQL:
//! every name in the statement comes from [`VIEWS`], every value is a bound
//! parameter, and MATRIOSHKA's own pools are left out by a bound list. It
//! runs in a read-only transaction with a time limit, as the read-only role
//! `mb_ask_reader`; without that role it refuses (and logs why).

use chrono::{DateTime, Duration, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;

/// A column's kind: what it may be filtered, grouped and measured by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Num,
    Time,
    Bool,
}

pub struct View {
    pub name: &'static str,
    /// The view in the database.
    pub table: &'static str,
    pub about: &'static str,
    /// The column that dates a row (`since_hours` counts back from now).
    pub time: &'static str,
    /// The longest `since_hours` (a graduate's seven-day look is taken a
    /// little after 168 hours, so the views of graduates reach further).
    pub max_hours: i64,
    /// The pool column left out for MATRIOSHKA's own pools, or none.
    pub pool: Option<&'static str>,
    /// The mint column left out for MATRIOSHKA's mint, or none.
    pub mint: Option<&'static str>,
    pub columns: &'static [(&'static str, Kind)],
}

pub const VIEWS: &[View] = &[
    View {
        name: "graduations",
        table: "ask_graduations",
        about: "coins that graduated from pump.fun to PumpSwap: pool, mint, symbol, graduated_at, sol_start (SOL in the pool at graduation)",
        time: "graduated_at",
        max_hours: MAX_HOURS,
        pool: Some("pool"),
        mint: Some("mint"),
        columns: &[
            ("pool", Kind::Text),
            ("mint", Kind::Text),
            ("symbol", Kind::Text),
            ("graduated_at", Kind::Time),
            ("sol_start", Kind::Num),
        ],
    },
    View {
        name: "looks",
        table: "ask_looks",
        about: "the brain's looks at each graduate 15m, 1h and 6h after graduating: pool, symbol, stage (15m|1h|6h), at, minutes, sol_start, sol (SOL in the pool then), sol_change_pct, trades, trades_h1, top10_pct and top1_pct (share held by the largest wallets), reserve_usd",
        time: "at",
        max_hours: MAX_HOURS,
        pool: Some("pool"),
        mint: None,
        columns: &[
            ("pool", Kind::Text),
            ("symbol", Kind::Text),
            ("stage", Kind::Text),
            ("at", Kind::Time),
            ("minutes", Kind::Num),
            ("sol_start", Kind::Num),
            ("sol", Kind::Num),
            ("sol_change_pct", Kind::Num),
            ("trades", Kind::Num),
            ("trades_h1", Kind::Num),
            ("top10_pct", Kind::Num),
            ("top1_pct", Kind::Num),
            ("reserve_usd", Kind::Num),
        ],
    },
    View {
        name: "checks",
        table: "ask_checks",
        about: "the brain's safety checks of coins: pool, symbol, at, passed (true|false), first_failed (the first rule it failed: authorities, holders, liquidity, age, lp_burned, canonical, honeypot, gt_score, lp_locked)",
        time: "at",
        max_hours: MAX_HOURS,
        pool: Some("pool"),
        mint: None,
        columns: &[
            ("pool", Kind::Text),
            ("symbol", Kind::Text),
            ("at", Kind::Time),
            ("passed", Kind::Bool),
            ("first_failed", Kind::Text),
        ],
    },
    View {
        name: "moves",
        table: "ask_moves",
        about: "SOL moving in or out of the pools System 1 watches: pool, symbol, kind (inflow|outflow|drop), at, sol, share_pct (of the pool), before_sol, after_sol",
        time: "at",
        max_hours: MAX_HOURS,
        pool: Some("pool"),
        mint: None,
        columns: &[
            ("pool", Kind::Text),
            ("symbol", Kind::Text),
            ("kind", Kind::Text),
            ("at", Kind::Time),
            ("sol", Kind::Num),
            ("share_pct", Kind::Num),
            ("before_sol", Kind::Num),
            ("after_sol", Kind::Num),
        ],
    },
    View {
        name: "price_paths",
        table: "ask_price_paths",
        about: "each graduate's price path, one row per coin: pool, mint, symbol, graduated_at, passed (the 15-minute check), sol_start (most graduate with about 85 SOL; some with far less), sol_15m, sol_1h, sol_6h, sol_24h, sol_3d, sol_7d, price_change_15m_pct, price_change_1h_pct, price_change_6h_pct, price_change_24h_pct, price_change_3d_pct and price_change_7d_pct (against the price at graduation), peak_change_pct, market_value_15m_usd … market_value_7d_usd, top1_pct_15m. The 24h, 3d and 7d looks are taken only for graduates whose pool still held a tenth of its starting SOL at the look before",
        time: "graduated_at",
        max_hours: GRADUATE_HOURS,
        pool: Some("pool"),
        mint: Some("mint"),
        columns: &[
            ("pool", Kind::Text),
            ("mint", Kind::Text),
            ("symbol", Kind::Text),
            ("graduated_at", Kind::Time),
            ("passed", Kind::Bool),
            ("sol_start", Kind::Num),
            ("sol_15m", Kind::Num),
            ("sol_1h", Kind::Num),
            ("sol_6h", Kind::Num),
            ("price_change_15m_pct", Kind::Num),
            ("price_change_1h_pct", Kind::Num),
            ("price_change_6h_pct", Kind::Num),
            ("peak_change_pct", Kind::Num),
            ("market_value_15m_usd", Kind::Num),
            ("market_value_1h_usd", Kind::Num),
            ("market_value_6h_usd", Kind::Num),
            ("top1_pct_15m", Kind::Num),
            ("sol_24h", Kind::Num),
            ("sol_3d", Kind::Num),
            ("sol_7d", Kind::Num),
            ("price_change_24h_pct", Kind::Num),
            ("price_change_3d_pct", Kind::Num),
            ("price_change_7d_pct", Kind::Num),
            ("market_value_24h_usd", Kind::Num),
            ("market_value_3d_usd", Kind::Num),
            ("market_value_7d_usd", Kind::Num),
        ],
    },
    View {
        name: "survival",
        table: "ask_survival",
        about: "how long each graduate's pool held up, one row per coin: pool, mint, symbol, graduated_at, passed, sol_start, hours_to_below_50pct and hours_to_below_10pct (hours after graduating of the first look that saw its pool's SOL below half or a tenth of its start: it fell by then; null if no look saw it), alive_24h, alive_3d and alive_7d (true: that look saw at least a tenth left; false: it had already fallen below a tenth; null: not known yet), last_look (15m|1h|6h|24h|3d|7d), sol_last, kept_pct_last",
        time: "graduated_at",
        max_hours: GRADUATE_HOURS,
        pool: Some("pool"),
        mint: Some("mint"),
        columns: &[
            ("pool", Kind::Text),
            ("mint", Kind::Text),
            ("symbol", Kind::Text),
            ("graduated_at", Kind::Time),
            ("passed", Kind::Bool),
            ("sol_start", Kind::Num),
            ("hours_to_below_50pct", Kind::Num),
            ("hours_to_below_10pct", Kind::Num),
            ("alive_24h", Kind::Bool),
            ("alive_3d", Kind::Bool),
            ("alive_7d", Kind::Bool),
            ("last_look", Kind::Text),
            ("sol_last", Kind::Num),
            ("kept_pct_last", Kind::Num),
        ],
    },
    View {
        name: "coin_checks",
        table: "ask_coin_checks",
        about: "coins visitors asked the brain to check (\"Check a coin\"): mint, symbol, at, verdict (passes|ruled_out|curve|incomplete), pool_sol, top10_pct",
        time: "at",
        max_hours: MAX_HOURS,
        pool: None,
        mint: Some("mint"),
        columns: &[
            ("mint", Kind::Text),
            ("symbol", Kind::Text),
            ("at", Kind::Time),
            ("verdict", Kind::Text),
            ("pool_sol", Kind::Num),
            ("top10_pct", Kind::Num),
        ],
    },
];

pub const MAX_LIMIT: i64 = 25;
pub const MAX_HOURS: i64 = 168;
/// The longest window of the views of graduates' outcomes (`price_paths`,
/// `survival`): two weeks, so the seven-day looks are in reach.
pub const GRADUATE_HOURS: i64 = 336;
const MAX_FILTERS: usize = 4;
const MAX_MEASURES: usize = 4;

/// A bound value.
#[derive(Clone, Debug, PartialEq)]
pub enum Bind {
    Text(String),
    Num(f64),
    Bool(bool),
    Since(DateTime<Utc>),
    List(Vec<String>),
}

/// A compiled query: the statement (a JSON array of rows) and its values.
#[derive(Debug, PartialEq)]
pub struct Compiled {
    pub sql: String,
    pub binds: Vec<Bind>,
    pub view: &'static str,
    /// The window it counts over (the last N hours), told to the model with the rows.
    pub since_hours: i64,
}

fn view(name: &str) -> Result<&'static View, String> {
    VIEWS.iter().find(|v| v.name == name).ok_or_else(|| {
        format!(
            "unknown view {:?}: one of {}",
            super::clean(name, 40),
            VIEWS.iter().map(|v| v.name).collect::<Vec<_>>().join(", ")
        )
    })
}

fn column(v: &View, name: &str) -> Result<(&'static str, Kind), String> {
    v.columns
        .iter()
        .find(|(c, _)| *c == name)
        .copied()
        .ok_or_else(|| {
            format!(
                "{} has no column {:?}: {}",
                v.name,
                super::clean(name, 40),
                v.columns.iter().map(|c| c.0).collect::<Vec<_>>().join(", ")
            )
        })
}

/// The `query` tool's input schema.
pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "view": {"type": "string", "enum": VIEWS.iter().map(|v| v.name).collect::<Vec<_>>()},
            "since_hours": {"type": "integer", "minimum": 1, "maximum": GRADUATE_HOURS,
                            "description": format!("Rows from the last N hours (default 24; at most {MAX_HOURS}, or {GRADUATE_HOURS} for price_paths and survival, whose rows are dated by graduation: a graduate's 7-day look is in rows older than 168 hours).")},
            "filters": {"type": "array", "maxItems": MAX_FILTERS, "items": {
                "type": "object",
                "properties": {
                    "column": {"type": "string"},
                    "op": {"type": "string", "enum": ["eq", "ne", "gt", "gte", "lt", "lte"]},
                    "value": {"type": ["string", "number", "boolean"]}
                },
                "required": ["column", "op", "value"], "additionalProperties": false}},
            "group_by": {"type": "string",
                         "description": "A text or true/false column, or \"hour\" or \"day\" of the view's time."},
            "measures": {"type": "array", "maxItems": MAX_MEASURES, "items": {
                "type": "object",
                "properties": {
                    "fn": {"type": "string", "enum": ["count", "avg", "min", "max", "sum"]},
                    "column": {"type": "string", "description": "A number column (not for count)."}
                },
                "required": ["fn"], "additionalProperties": false}},
            "order_by": {"type": "string",
                         "description": "A column, or m1..m4 for a measure, or the group; desc by default."},
            "order": {"type": "string", "enum": ["desc", "asc"]},
            "limit": {"type": "integer", "minimum": 1, "maximum": MAX_LIMIT}
        },
        "required": ["view"],
        "additionalProperties": false
    })
}

/// The views in words, for the tool's description.
pub fn views_words() -> String {
    VIEWS
        .iter()
        .map(|v| format!("{}: {}", v.name, v.about))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Compiles a request against the views, leaving out `ours` (pools and
/// mints of the edition's own coin); `since_hours` counts back from `now`.
pub fn compile(input: &Value, ours: &[String], now: DateTime<Utc>) -> Result<Compiled, String> {
    let obj = input.as_object().ok_or("expected an object")?;
    for k in obj.keys() {
        if !matches!(
            k.as_str(),
            "view"
                | "since_hours"
                | "filters"
                | "group_by"
                | "measures"
                | "order_by"
                | "order"
                | "limit"
        ) {
            return Err(format!("unknown field {:?}", super::clean(k, 40)));
        }
    }
    let v = view(input["view"].as_str().ok_or("view is required")?)?;
    let hours = match &input["since_hours"] {
        Value::Null => 24,
        h => h
            .as_i64()
            .filter(|h| (1..=v.max_hours).contains(h))
            .ok_or(format!("since_hours: 1 to {} for {}", v.max_hours, v.name))?,
    };
    let limit = match &input["limit"] {
        Value::Null => 10,
        l => l
            .as_i64()
            .filter(|l| (1..=MAX_LIMIT).contains(l))
            .ok_or(format!("limit: 1 to {MAX_LIMIT}"))?,
    };
    let mut binds = vec![
        Bind::Since(now - Duration::hours(hours)),
        Bind::List(ours.to_vec()),
    ];
    let mut wh = vec![format!("{} >= $1", v.time)];
    if let Some(p) = v.pool {
        wh.push(format!("{p} <> ALL ($2::text[])"));
    }
    if let Some(m) = v.mint {
        wh.push(format!("{m} <> ALL ($2::text[])"));
    }
    let filters = match &input["filters"] {
        Value::Null => vec![],
        Value::Array(a) if a.len() <= MAX_FILTERS => a.clone(),
        _ => return Err(format!("filters: at most {MAX_FILTERS}")),
    };
    for f in &filters {
        let (col, kind) = column(v, f["column"].as_str().ok_or("a filter needs a column")?)?;
        let op = match f["op"].as_str().unwrap_or("") {
            "eq" => "=",
            "ne" => "<>",
            "gt" => ">",
            "gte" => ">=",
            "lt" => "<",
            "lte" => "<=",
            o => return Err(format!("unknown op {:?}", super::clean(o, 10))),
        };
        let b = match (kind, &f["value"]) {
            (Kind::Text, Value::String(s)) if s.chars().count() <= 64 => Bind::Text(s.clone()),
            (Kind::Num, x) if x.as_f64().is_some_and(f64::is_finite) => {
                Bind::Num(x.as_f64().unwrap_or(0.0))
            }
            (Kind::Bool, Value::Bool(x)) => Bind::Bool(*x),
            (Kind::Time, _) => return Err(format!("{col}: use since_hours for times")),
            _ => return Err(format!("{col}: a value of the wrong kind")),
        };
        if matches!(kind, Kind::Text | Kind::Bool) && !matches!(op, "=" | "<>") {
            return Err(format!("{col}: only eq or ne"));
        }
        binds.push(b);
        wh.push(format!("{col} {op} ${}", binds.len()));
    }
    let group = match input["group_by"].as_str() {
        None => None,
        Some("hour") => Some((
            "hour".to_string(),
            format!("date_trunc('hour', {})", v.time),
        )),
        Some("day") => Some(("day".to_string(), format!("date_trunc('day', {})", v.time))),
        Some(g) => {
            let (col, kind) = column(v, g)?;
            if !matches!(kind, Kind::Text | Kind::Bool) {
                return Err(format!(
                    "{col}: group by a text or true/false column, hour or day"
                ));
            }
            Some((col.to_string(), col.to_string()))
        }
    };
    let measures = match &input["measures"] {
        Value::Null => vec![],
        Value::Array(a) if a.len() <= MAX_MEASURES => a.clone(),
        _ => return Err(format!("measures: at most {MAX_MEASURES}")),
    };
    let mut select: Vec<String> = vec![];
    let mut names: Vec<String> = vec![];
    if let Some((name, expr)) = &group {
        select.push(format!("{expr} AS {name}"));
        names.push(name.clone());
    }
    for (i, m) in measures.iter().enumerate() {
        let f = m["fn"].as_str().unwrap_or("");
        let alias = format!("m{}", i + 1);
        let expr = match (f, m["column"].as_str()) {
            ("count", _) => "count(*)".to_string(),
            ("avg" | "min" | "max" | "sum", Some(c)) => {
                let (col, kind) = column(v, c)?;
                if kind != Kind::Num {
                    return Err(format!("{f}: {col} isn't a number column"));
                }
                if f == "avg" {
                    format!("round(avg({col})::numeric, 2)::float8")
                } else {
                    format!("{f}({col})")
                }
            }
            ("avg" | "min" | "max" | "sum", None) => return Err(format!("{f} needs a column")),
            (o, _) => return Err(format!("unknown measure {:?}", super::clean(o, 10))),
        };
        select.push(format!("{expr} AS {alias}"));
        names.push(alias);
    }
    let grouped = group.is_some() || !measures.is_empty();
    if !grouped {
        for (c, _) in v.columns {
            select.push((*c).to_string());
            names.push((*c).to_string());
        }
    }
    let dir = match input["order"].as_str() {
        None | Some("desc") => "DESC",
        Some("asc") => "ASC",
        Some(o) => return Err(format!("order: desc or asc, not {:?}", super::clean(o, 10))),
    };
    let order = match input["order_by"].as_str() {
        Some(o) if names.iter().any(|n| n == o) => format!("{o} {dir} NULLS LAST"),
        Some(o) => {
            return Err(format!(
                "order_by {:?}: one of {}",
                super::clean(o, 40),
                names.join(", ")
            ));
        }
        None if !grouped => format!("{} DESC", v.time),
        None if !measures.is_empty() => format!("m1 {dir} NULLS LAST"),
        None => format!("{} {dir}", names[0]),
    };
    let group_sql = group
        .as_ref()
        .map(|(_, expr)| format!(" GROUP BY {expr}"))
        .unwrap_or_default();
    let sql = format!(
        "SELECT coalesce(json_agg(t), '[]'::json) FROM (SELECT {} FROM {} WHERE {}{} ORDER BY {} LIMIT {}) t",
        select.join(", "),
        v.table,
        wh.join(" AND "),
        group_sql,
        order,
        limit
    );
    Ok(Compiled {
        sql,
        binds,
        view: v.name,
        since_hours: hours,
    })
}

/// Whether the read-only role is there and may read the views. A yes is
/// kept for the process; a no isn't (it is asked again next time, so the
/// role can be added without a restart).
async fn role(pg: &PgPool, cell: &tokio::sync::OnceCell<bool>) -> anyhow::Result<bool> {
    if let Some(ok) = cell.get() {
        return Ok(*ok);
    }
    let ok = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'mb_ask_reader')
            AND has_table_privilege('mb_ask_reader', 'ask_looks', 'SELECT')
            AND pg_has_role(current_user, 'mb_ask_reader', 'MEMBER')",
    )
    .fetch_one(pg)
    .await?;
    if ok {
        let _ = cell.set(true);
    }
    Ok(ok)
}

/// Runs a compiled query: read-only, 3 seconds at most, always as the
/// read-only role `mb_ask_reader`. Without the role (a database whose user
/// can't create roles, where migration 9006 skipped it) the query is
/// refused and logged, never run as the brain's own user.
pub async fn run(
    pg: &PgPool,
    cell: &tokio::sync::OnceCell<bool>,
    q: &Compiled,
) -> anyhow::Result<Value> {
    if !role(pg, cell).await? {
        tracing::warn!(
            "ask: the read-only role mb_ask_reader is missing or can't read the ask_* views, so Ask's queries are refused; create it as migration 9006 does (NOLOGIN, SELECT on the ask_* views, granted to the brain's user)"
        );
        anyhow::bail!("Ask's read-only role mb_ask_reader isn't there");
    }
    let mut tx = pg.begin().await?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout = '3s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL ROLE mb_ask_reader")
        .execute(&mut *tx)
        .await?;
    let mut s = sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(q.sql.clone()));
    for b in &q.binds {
        s = match b {
            Bind::Text(t) => s.bind(t.clone()),
            Bind::Num(n) => s.bind(*n),
            Bind::Bool(x) => s.bind(*x),
            Bind::Since(t) => s.bind(*t),
            Bind::List(l) => s.bind(l.clone()),
        };
    }
    let rows = s.fetch_one(&mut *tx).await?;
    tx.rollback().await?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ours() -> Vec<String> {
        vec!["OURPOOL".into()]
    }

    fn now() -> DateTime<Utc> {
        use chrono::TimeZone;
        Utc.with_ymd_and_hms(2026, 12, 19, 1, 0, 0).unwrap()
    }

    #[test]
    fn a_ranking_compiles_to_bound_sql() {
        let q = compile(
            &json!({"view": "looks", "filters": [{"column": "stage", "op": "eq", "value": "1h"}],
                    "order_by": "sol_change_pct", "limit": 5}),
            &ours(),
            now(),
        )
        .unwrap();
        assert_eq!(q.view, "looks");
        assert!(q.sql.contains("FROM ask_looks WHERE at >= $1"));
        assert!(q.sql.contains("pool <> ALL ($2::text[])"));
        assert!(q.sql.contains("stage = $3"));
        assert!(
            q.sql
                .contains("ORDER BY sol_change_pct DESC NULLS LAST LIMIT 5")
        );
        assert_eq!(
            q.binds,
            vec![
                Bind::Since(now() - Duration::hours(24)),
                Bind::List(ours()),
                Bind::Text("1h".into())
            ]
        );
        assert!(!q.sql.contains("1h"), "values are bound, never written in");
    }

    #[test]
    fn groups_and_measures() {
        let q = compile(
            &json!({"view": "checks", "group_by": "first_failed", "measures": [{"fn": "count"}],
                    "filters": [{"column": "passed", "op": "eq", "value": false}], "since_hours": 48}),
            &ours(),
            now(),
        )
        .unwrap();
        assert!(
            q.sql
                .contains("SELECT first_failed AS first_failed, count(*) AS m1 FROM ask_checks")
        );
        assert!(
            q.sql
                .contains("GROUP BY first_failed ORDER BY m1 DESC NULLS LAST LIMIT 10")
        );
        assert_eq!(q.binds[0], Bind::Since(now() - Duration::hours(48)));
        assert_eq!(q.binds[2], Bind::Bool(false));
        let q = compile(
            &json!({"view": "graduations", "group_by": "hour", "measures": [{"fn": "count"}, {"fn": "avg", "column": "sol_start"}],
                    "order_by": "hour", "order": "asc"}),
            &ours(),
            now(),
        )
        .unwrap();
        assert!(q.sql.contains("date_trunc('hour', graduated_at) AS hour"));
        assert!(
            q.sql
                .contains("round(avg(sol_start)::numeric, 2)::float8 AS m2")
        );
        assert!(q.sql.contains("mint <> ALL ($2::text[])"));
        assert!(q.sql.contains("ORDER BY hour ASC NULLS LAST"));
    }

    #[test]
    fn anything_outside_the_views_is_refused() {
        let bad = [
            json!({"view": "community_sessions"}),
            json!({"view": "looks; DROP TABLE pools"}),
            json!({"view": "looks", "sql": "SELECT 1"}),
            json!({"view": "looks", "filters": [{"column": "wallet", "op": "eq", "value": "x"}]}),
            json!({"view": "looks", "filters": [{"column": "sol", "op": "like", "value": 1}]}),
            json!({"view": "looks", "filters": [{"column": "sol", "op": "gt", "value": "1; --"}]}),
            json!({"view": "looks", "filters": [{"column": "stage", "op": "gt", "value": "1h"}]}),
            json!({"view": "looks", "filters": [{"column": "at", "op": "gt", "value": "2026"}]}),
            json!({"view": "looks", "group_by": "sol"}),
            json!({"view": "looks", "group_by": "pool) t; --"}),
            json!({"view": "looks", "measures": [{"fn": "sum", "column": "symbol"}]}),
            json!({"view": "looks", "measures": [{"fn": "pg_sleep"}]}),
            json!({"view": "looks", "order_by": "random()"}),
            json!({"view": "looks", "order": "sideways"}),
            json!({"view": "looks", "limit": 1000}),
            json!({"view": "looks", "since_hours": 100000}),
            json!({"view": "looks", "filters": [{"column": "stage", "op": "eq", "value": "x".repeat(65)}]}),
            json!("looks"),
        ];
        for b in bad {
            assert!(compile(&b, &ours(), now()).is_err(), "{b}");
        }
    }

    #[test]
    fn seven_day_outcomes_are_in_reach() {
        // A graduate's 7-day look is taken a little after 168 hours, so the
        // views of graduates reach two weeks back; the others stay at a week.
        for v in ["survival", "price_paths"] {
            let q = compile(&json!({"view": v, "since_hours": 200}), &ours(), now()).unwrap();
            assert_eq!(q.binds[0], Bind::Since(now() - Duration::hours(200)));
            assert!(compile(&json!({"view": v, "since_hours": 337}), &ours(), now()).is_err());
        }
        let e = compile(
            &json!({"view": "looks", "since_hours": 200}),
            &ours(),
            now(),
        )
        .unwrap_err();
        assert!(e.contains("1 to 168"), "{e}");
    }

    #[test]
    fn every_view_compiles_plain() {
        for v in VIEWS {
            let q = compile(&json!({"view": v.name}), &ours(), now()).unwrap();
            assert!(q.sql.contains(v.table));
            assert!(q.sql.contains(&format!("ORDER BY {} DESC", v.time)));
        }
    }
}

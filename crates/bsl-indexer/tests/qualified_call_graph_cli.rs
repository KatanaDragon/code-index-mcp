// `bsl-indexer get-callers M.X` — процедура X модуля M, а не строка `M.X`.
//
// ТЗ docs/tz-qualified-call-graph.md, п. 2.6: CLI ходит через тот же
// `Storage::get_callers`, что и MCP, и исправляется вместе с ним. Проверяем
// отдельным процессом на базе, собранной вручную: голый вызов процедуры
// изнутри её общего модуля должен попасть в ответ, голый вызов одноимённой
// процедуры формы — нет.
//
// CODE_INDEX_HOME указывает на пустой каталог: без daemon.toml база ищется в
// `<корень>/.code-index/index.db`, а конфиг машины разработчика не читается.

use std::path::Path;
use std::process::Command;

use code_index_core::storage::models::{CallRecord, FileRecord, FunctionRecord};
use code_index_core::storage::Storage;

fn файл(st: &Storage, path: &str) -> i64 {
    st.upsert_file(&FileRecord {
        id: None,
        path: path.to_string(),
        content_hash: format!("h-{}", path),
        language: "bsl".to_string(),
        lines_total: 10,
        indexed_at: "2026-12-08".to_string(),
        mtime: None,
        file_size: None,
    })
    .expect("upsert_file")
}

fn процедура(st: &Storage, file_id: i64, name: &str) {
    st.insert_functions(&[FunctionRecord {
        file_id,
        name: name.to_string(),
        line_start: 1,
        line_end: 2,
        ..Default::default()
    }])
    .expect("insert_functions");
}

fn вызов(st: &Storage, file_id: i64, caller: &str, callee: &str, line: usize) {
    st.insert_calls(&[CallRecord {
        id: None,
        file_id,
        caller: caller.to_string(),
        callee: callee.to_string(),
        line,
    }])
    .expect("insert_calls");
}

/// Собрать базу индекса в `<root>/.code-index/index.db`.
fn собрать_базу(root: &Path) {
    let dir = root.join(".code-index");
    std::fs::create_dir_all(&dir).expect(".code-index");
    let st = Storage::open_file(&dir.join("index.db")).expect("open_file");
    let common = файл(&st, "CommonModules/КРБ_ГСМ/Ext/Module.bsl");
    процедура(&st, common, "ТребуетсяЗаполнениеСтроки");
    процедура(&st, common, "ЗаполнитьСтроку");
    let form = файл(&st, "Documents/Путевой/Forms/Форма/Ext/Form/Module.bsl");
    процедура(&st, form, "ТребуетсяЗаполнениеСтроки");
    вызов(
        &st,
        common,
        "ЗаполнитьСтроку",
        "ТребуетсяЗаполнениеСтроки",
        14,
    );
    вызов(
        &st,
        common,
        "ЗаполнитьСтроку",
        "ТребуетсяЗаполнениеСтроки",
        30,
    );
    вызов(&st, form, "ПриОткрытии", "ТребуетсяЗаполнениеСтроки", 7);
    вызов(
        &st,
        form,
        "ПриОткрытии",
        "КРБ_ГСМ.ТребуетсяЗаполнениеСтроки",
        8,
    );
}

/// `bsl-indexer get-callers <name> --path <root>` → разобранный JSON-массив.
fn get_callers(root: &Path, home: &Path, name: &str) -> Vec<serde_json::Value> {
    let out = Command::new(env!("CARGO_BIN_EXE_bsl-indexer"))
        .args(["get-callers", name, "--path"])
        .arg(root)
        .env("CODE_INDEX_HOME", home)
        .env_remove("RUST_LOG")
        .output()
        .expect("запуск bsl-indexer");
    assert!(
        out.status.success(),
        "get-callers {} завершился с {:?}: {}",
        name,
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).expect("stdout UTF-8");
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("не JSON ({}): {}", e, text))
}

fn строки(records: &[serde_json::Value]) -> Vec<i64> {
    records
        .iter()
        .map(|r| r["line"].as_i64().expect("line"))
        .collect()
}

#[test]
fn get_callers_квалифицированное_имя_видит_вызовы_изнутри_модуля() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join("repo");
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&root).expect("repo");
    std::fs::create_dir_all(&home).expect("home");
    собрать_базу(&root);

    // Квалифицированное: голые вызовы изнутри модуля (стр. 14, 30) и вызов с
    // префиксом из формы (стр. 8); голый вызов одноимённой процедуры формы
    // (стр. 7) не берётся. До правки ответ был [8].
    let q = get_callers(&root, &home, "КРБ_ГСМ.ТребуетсяЗаполнениеСтроки");
    let mut lines = строки(&q);
    lines.sort();
    assert_eq!(lines, vec![8, 14, 30], "{:?}", q);

    // Голое имя — как раньше: все одноимённые плюс форма `Модуль.Имя`.
    let bare = get_callers(&root, &home, "ТребуетсяЗаполнениеСтроки");
    let mut lines = строки(&bare);
    lines.sort();
    assert_eq!(lines, vec![7, 8, 14, 30], "{:?}", bare);

    // Квалификатор без определения — буквальный ответ (пусто).
    assert!(get_callers(&root, &home, "ДругойМодуль.ТребуетсяЗаполнениеСтроки").is_empty());
}

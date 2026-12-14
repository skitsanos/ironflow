use super::*;

#[test]
fn depth_budget_reports_nested_path() {
    let lua = Lua::new();
    let leaf = lua.create_table().unwrap();
    leaf.set("value", 1).unwrap();
    let middle = lua.create_table().unwrap();
    middle.set("child", leaf).unwrap();
    let root = lua.create_table().unwrap();
    root.set("child", middle).unwrap();

    let limits = ConversionLimits {
        max_depth: 1,
        max_nodes: 100,
    };
    let error = LuaToJsonConverter::new(&lua, limits)
        .convert(&LuaValue::Table(root), "$", 0)
        .unwrap_err();

    let message = error.to_string();
    assert!(message.contains("maximum depth 1"), "{message}");
    assert!(message.contains("$.child.child"), "{message}");
}

#[test]
fn node_budget_rejects_large_table_before_collecting_it() {
    let lua = Lua::new();
    let table = lua.create_table().unwrap();
    table.set("first", 1).unwrap();
    table.set("second", 2).unwrap();

    let limits = ConversionLimits {
        max_depth: 10,
        max_nodes: 2,
    };
    let error = LuaToJsonConverter::new(&lua, limits)
        .convert(&LuaValue::Table(table), "$", 0)
        .unwrap_err();

    let message = error.to_string();
    assert!(message.contains("maximum node count 2"), "{message}");
    assert!(message.contains("table at $"), "{message}");
}

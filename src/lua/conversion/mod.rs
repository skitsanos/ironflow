use anyhow::Result;
use mlua::prelude::*;

use crate::engine::types::Context;

use self::json_to_lua::JsonToLuaConverter;
use self::lua_to_json::LuaToJsonConverter;

mod json_parse;
mod json_to_lua;
mod lua_to_json;
mod path;

#[cfg(test)]
mod context_tests;
#[cfg(test)]
mod json_parse_tests;

pub(super) const OBJECT_METATABLE_REGISTRY_KEY: &str = "__ironflow_json_object_metatable";

#[derive(Clone, Copy)]
pub(super) struct ConversionLimits {
    pub(super) max_depth: usize,
    pub(super) max_nodes: usize,
}

impl Default for ConversionLimits {
    /// Read from the environment on every construction, like every other
    /// `IRONFLOW_MAX_*` ceiling. These were previously hardcoded, which left a
    /// flow that legitimately builds a large structure with no escape hatch
    /// short of recompiling (IF-058).
    fn default() -> Self {
        Self {
            max_depth: crate::util::limits::max_conversion_depth() as usize,
            max_nodes: crate::util::limits::max_conversion_nodes() as usize,
        }
    }
}

/// Register the JSON helpers shared by flow loading and executable Lua nodes.
pub(crate) fn register_json_globals(lua: &Lua) -> Result<()> {
    let globals = lua.globals();
    let object_metatable = match lua.named_registry_value::<LuaTable>(OBJECT_METATABLE_REGISTRY_KEY)
    {
        Ok(metatable) => metatable,
        Err(_) => {
            let metatable = lua.create_table()?;
            lua.set_named_registry_value(OBJECT_METATABLE_REGISTRY_KEY, metatable.clone())?;
            metatable
        }
    };

    // The text is borrowed from the Lua string and parsed straight into Lua
    // values, so nothing the size of the document is held outside the Lua
    // memory limit (IF-189).
    let parse_fn = lua.create_function(|lua, data: LuaString| {
        let text = data.to_str()?;
        json_parse::parse(lua, &text, ConversionLimits::default())
    })?;
    globals.set("json_parse", parse_fn)?;

    let stringify_fn = lua.create_function(|lua, value: LuaValue| {
        let json = lua_value_to_json(lua, &value).map_err(LuaError::external)?;
        serde_json::to_string(&json).map_err(|error| LuaError::RuntimeError(error.to_string()))
    })?;
    globals.set("json_stringify", stringify_fn)?;

    let array_fn = lua.create_function(|lua, table: LuaTable| {
        table.set_metatable(Some(lua.array_metatable()))?;
        Ok(table)
    })?;
    globals.set("json_array", array_fn)?;

    let object_fn = lua.create_function(move |_, table: LuaTable| {
        table.set_metatable(Some(object_metatable.clone()))?;
        Ok(table)
    })?;
    globals.set("json_object", object_fn)?;
    globals.set("json_null", lua.null())?;

    Ok(())
}

/// Convert a JSON value to a bounded Lua representation.
///
/// Arrays carry mlua's array metatable so an empty array remains distinct from
/// an empty object. JSON null uses mlua's non-nil null sentinel so object fields
/// and array positions survive a round trip.
pub(crate) fn json_value_to_lua(lua: &Lua, value: &serde_json::Value) -> Result<LuaValue> {
    JsonToLuaConverter::new(lua, ConversionLimits::default()).convert(value, "$", 0)
}

/// Convert a context snapshot with one cumulative budget, including its object root.
pub(crate) fn context_to_lua(lua: &Lua, ctx: &Context) -> Result<LuaValue> {
    JsonToLuaConverter::new(lua, ConversionLimits::default()).convert_context(ctx)
}

/// Convert a Lua value to JSON using the default bounded conversion policy.
pub(crate) fn lua_value_to_json(lua: &Lua, value: &LuaValue) -> Result<serde_json::Value> {
    lua_value_to_json_at(lua, value, "$")
}

/// Convert a Lua value to JSON and use `path` as the root in diagnostics.
pub(crate) fn lua_value_to_json_at(
    lua: &Lua,
    value: &LuaValue,
    path: &str,
) -> Result<serde_json::Value> {
    LuaToJsonConverter::new(lua, ConversionLimits::default()).convert(value, path, 0)
}

/// Aggregate materialization cost across a flow, independent of Lua sharing
/// and the per-conversion depth and node limits. Not an allocator/RSS bound.
pub(super) struct ConfigBudget {
    limit: usize,
    remaining: usize,
}

impl ConfigBudget {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            limit,
            remaining: limit,
        }
    }

    fn charge(&mut self, bytes: usize, path: &str) -> Result<()> {
        self.remaining = self.remaining.checked_sub(bytes).ok_or_else(|| {
            anyhow::anyhow!(
                "flow configuration exceeds the {}-byte materialization limit at {path}",
                self.limit
            )
        })?;
        Ok(())
    }

    pub(super) fn convert_step(
        &mut self,
        lua: &Lua,
        table: LuaTable,
        step: &str,
    ) -> Result<serde_json::Value> {
        let path = format!("$.steps[{}].config", serde_json::to_string(step)?);
        self.charge(size_of::<serde_json::Value>(), &path)?;
        let mut converter = LuaToJsonConverter::new(lua, ConversionLimits::default());
        converter.config_budget = Some(self);
        let mut config = converter.convert(&LuaValue::Table(table), &path, 0)?;
        if let Some(fields) = config.as_object_mut() {
            // Count the materialized factory metadata as well as the injected name.
            const NAME: &str = "_step_name";
            self.charge(
                size_of::<serde_json::Value>() + size_of::<String>() + NAME.len(),
                &path,
            )?;
            self.charge(step.len(), &path)?;
            fields.insert(
                NAME.to_string(),
                serde_json::Value::String(step.to_string()),
            );
            fields.remove("_node_type");
        }
        Ok(config)
    }
}

/// Coerce a Lua value into a string for log output.
pub(crate) fn lua_to_log_string(lua: &Lua, value: &LuaValue) -> Result<String> {
    match value {
        LuaValue::String(string) => Ok(string
            .to_str()
            .map_err(|error| anyhow::anyhow!("Lua log string is not valid UTF-8: {error}"))?
            .to_string()),
        LuaValue::Boolean(boolean) => Ok(boolean.to_string()),
        LuaValue::Integer(integer) => Ok(integer.to_string()),
        LuaValue::Number(number) => Ok(number.to_string()),
        LuaValue::Nil => Ok("nil".to_string()),
        value if value.is_null() => Ok("null".to_string()),
        _ => Ok(serde_json::to_string(&lua_value_to_json(lua, value)?)?),
    }
}

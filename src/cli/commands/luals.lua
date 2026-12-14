---@class IronFlowNode
---@field _node_type string

---@class IronFlowCodeNode
---@field _node_type "code"

---@alias IronFlowContext table<string, any>
---@alias IronFlowHandler fun(ctx: IronFlowContext): any

---@class IronFlowWorkflow
local Workflow = {}

---@overload fun(self: IronFlowWorkflow, name: string, handler: IronFlowHandler|IronFlowCodeNode): IronFlowCodeStep
---@param name string
---@param node IronFlowNode
---@return IronFlowStep
function Workflow:step(name, node) end

---The condition fixes the route. Use depends_on for its inputs.
---@overload fun(self: IronFlowWorkflow, condition: string, name: string, handler: IronFlowHandler|IronFlowCodeNode): IronFlowGuardedCodeStep
---@param condition string
---@param name string
---@param node IronFlowNode
---@return IronFlowGuardedStep
function Workflow:step_if(condition, name, node) end

Flow = {}

---@param name string
---@return IronFlowWorkflow
function Flow.new(name) end

---@param key string
---@return string?
function env(key) end

---@param ... any
function log(...) end

---@return string
function uuid4() end

---@return string
function now_rfc3339() end

---@return integer
function now_unix_ms() end

---@param text string
---@return any
function json_parse(text) end

---@param value any
---@return string
function json_stringify(value) end

---@generic T: table
---@param value T
---@return T
function json_array(value) end

---@generic T: table
---@param value T
---@return T
function json_object(value) end

---@type lightuserdata
json_null = nil

---Only available during code execution.
---@type IronFlowContext
ctx = {}

---Only available during code execution.
---@param bytes string
---@return string
function base64_encode(bytes) end

---Only available during code execution.
---@param text string
---@return string
function base64_decode(text) end

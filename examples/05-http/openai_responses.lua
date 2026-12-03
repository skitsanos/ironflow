-- OpenAI Responses API
-- Uses POST /v1/responses with gpt-6-luna
-- Requirements: network access and OPENAI_API_KEY.
local flow = Flow.new("openai_responses")

-- Default only an omitted prompt so invalid caller input is not hidden.
flow:step("prepare_input", nodes.code({
    source = function(ctx)
        local prompt = ctx.prompt
        if prompt == nil then
            prompt = "What is the capital of France?"
        end
        return { prompt = prompt }
    end
}))

-- Call the Responses API
flow:step("respond", nodes.http_post({
    url = "https://api.openai.com/v1/responses",
    auth = { type = "bearer", token = env("OPENAI_API_KEY") },
    headers = { ["Content-Type"] = "application/json" },
    body = {
        model = "gpt-6-luna",
        input = {
            { role = "user", content = "${ctx.prompt}" }
        },
        instructions = "You are a helpful assistant. Reply concisely.",
        reasoning = { effort = "low" }
    },
    timeout = 30,
    output_key = "response"
})):depends_on("prepare_input")

-- Keep response parsing simple and resilient for responses payload shapes.
flow:step("extract_response", nodes.code({
    source = function(ctx)
        local response = ctx.response_data or {}
        local output = response.output or {}
        local parts = {}

        if type(output) == "table" then
            for _, item in ipairs(output) do
                if type(item) == "table" and item.type == "message" then
                    if type(item.content) == "string" then
                        table.insert(parts, item.content)
                    elseif type(item.content) == "table" then
                        for _, part in ipairs(item.content) do
                            if type(part) == "table" and part.type == "output_text"
                                and type(part.text) == "string" then
                                table.insert(parts, part.text)
                            end
                        end
                    end
                end
            end
        end

        local text = table.concat(parts)
        if text == "" then
            if type(response.output_text) == "string" then
                text = response.output_text
            elseif type(response.content) == "string" then
                text = response.content
            end
        end

        if text == "" then
            text = json_stringify(response)
        end

        return { response_data = text }
    end
})):depends_on("respond")

-- Log the response
flow:step("show", nodes.log({
    message = "Response: ${ctx.response_data}",
    level = "info"
})):depends_on("extract_response")

return flow

-- Run with:
--   ironflow run examples/05-http/openai_responses.lua \
--     --context '{"prompt": "What is the capital of France?"}'

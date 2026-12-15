-- Phase 7 (7.3): the owner's built-in chat. A conversation runs at one scope
-- (the agent scope its tools act with; never owner). Messages keep the
-- Messages API's content blocks exactly as they were sent or received, so a
-- conversation replays unchanged (tool calls and their results included).
-- Every model call's usage and cost is a row in chat_calls; the daily spend
-- cap sums them. Memos, claims and proposals written from a conversation
-- carry session 'chat:<id>'; agenda items it claims or closes name
-- 'agent:chat.<id>'.

CREATE TABLE chat_conversations (
    id          bigserial PRIMARY KEY,
    title       text NOT NULL DEFAULT '',
    scope       text NOT NULL CHECK (scope IN ('read', 'memo', 'propose')),
    model       text NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX chat_conversations_updated ON chat_conversations (updated_at DESC);

CREATE TABLE chat_calls (
    id                  bigserial PRIMARY KEY,
    conversation_id     bigint NOT NULL REFERENCES chat_conversations (id) ON DELETE CASCADE,
    at                  timestamptz NOT NULL DEFAULT now(),
    model               text NOT NULL,
    input_tokens        bigint NOT NULL DEFAULT 0,
    output_tokens       bigint NOT NULL DEFAULT 0,
    cache_write_tokens  bigint NOT NULL DEFAULT 0,
    cache_read_tokens   bigint NOT NULL DEFAULT 0,
    cost_usd            double precision NOT NULL DEFAULT 0,
    stop_reason         text
);
CREATE INDEX chat_calls_at ON chat_calls (at);
CREATE INDEX chat_calls_conversation ON chat_calls (conversation_id);

CREATE TABLE chat_messages (
    id               bigserial PRIMARY KEY,
    conversation_id  bigint NOT NULL REFERENCES chat_conversations (id) ON DELETE CASCADE,
    seq              integer NOT NULL,
    role             text NOT NULL CHECK (role IN ('user', 'assistant')),
    content          jsonb NOT NULL CHECK (jsonb_typeof(content) = 'array'),
    call_id          bigint REFERENCES chat_calls (id),
    created_at       timestamptz NOT NULL DEFAULT now(),
    UNIQUE (conversation_id, seq)
);

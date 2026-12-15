-- What the brain uses of metered providers other than CoinGecko (Helius),
-- per minute and product ("rpc", "websocket"), counted where requests leave
-- and data arrives. Credits follow the provider's published rates; the
-- provider's own dashboard is the bill.
CREATE TABLE provider_usage (
    provider  text             NOT NULL,
    product   text             NOT NULL,
    bucket    timestamptz      NOT NULL,
    calls     bigint           NOT NULL DEFAULT 0,
    messages  bigint           NOT NULL DEFAULT 0,
    bytes     bigint           NOT NULL DEFAULT 0,
    credits   double precision NOT NULL DEFAULT 0,
    PRIMARY KEY (provider, product, bucket)
);

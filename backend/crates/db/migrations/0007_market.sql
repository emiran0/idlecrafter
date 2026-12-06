-- Player market (GAME_DESIGN §11, D40). A listing holds its escrow; trades record each fill.
-- Sellers collect proceeds and returned escrow at their next request.

CREATE TABLE market_listings (
    id              uuid PRIMARY KEY,
    seller_id       uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    item_key        text NOT NULL,
    -- Instance listings: { equipment, tier, upgrade_level }; NULL for stackable items.
    instance        jsonb,
    qty_total       bigint NOT NULL CHECK (qty_total > 0),
    qty_remaining   bigint NOT NULL CHECK (qty_remaining >= 0 AND qty_remaining <= qty_total),
    unit_price      bigint NOT NULL CHECK (unit_price > 0),
    status          text NOT NULL CHECK (status IN ('active', 'sold_out', 'cancelled', 'expired')),
    created_at      timestamptz NOT NULL,
    expires_at      timestamptz NOT NULL,
    closed_at       timestamptz,
    -- The unsold remainder went back to the seller (or was destroyed with the account).
    escrow_returned boolean NOT NULL DEFAULT false,
    CHECK (instance IS NULL OR qty_total = 1)
);
CREATE INDEX market_listings_browse_idx ON market_listings (item_key, unit_price, created_at, id)
    WHERE status = 'active';
CREATE INDEX market_listings_price_idx ON market_listings (unit_price, created_at, id)
    WHERE status = 'active';
CREATE INDEX market_listings_seller_idx ON market_listings (seller_id, status);
CREATE INDEX market_listings_expiry_idx ON market_listings (expires_at) WHERE status = 'active';

CREATE TABLE market_trades (
    id          uuid PRIMARY KEY,
    listing_id  uuid NOT NULL REFERENCES market_listings (id) ON DELETE CASCADE,
    buyer_id    uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    seller_id   uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    item_key    text NOT NULL,
    instance    jsonb,
    qty         bigint NOT NULL CHECK (qty > 0),
    unit_price  bigint NOT NULL CHECK (unit_price > 0),
    fee         bigint NOT NULL CHECK (fee >= 0),
    proceeds    bigint NOT NULL CHECK (proceeds >= 0),
    created_at  timestamptz NOT NULL,
    paid_out_at timestamptz
);
CREATE INDEX market_trades_unpaid_idx ON market_trades (seller_id) WHERE paid_out_at IS NULL;
CREATE INDEX market_trades_item_idx ON market_trades (item_key, created_at);
CREATE INDEX market_trades_buyer_idx ON market_trades (buyer_id, created_at DESC);
CREATE INDEX market_trades_seller_idx ON market_trades (seller_id, created_at DESC);

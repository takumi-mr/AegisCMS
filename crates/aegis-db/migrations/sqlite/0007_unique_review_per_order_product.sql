-- 商品レビューは 1 注文・1 商品につき 1 件（docs/commerce.md）。アプリの確認だけでは同時の投稿を防げないので、
-- 一意の索引にする。先に、重複して入っていたレビューのうち、最初に投稿された 1 件だけを残して消す
DELETE FROM _aegis_reviews WHERE EXISTS (SELECT 1 FROM _aegis_reviews AS older WHERE older.order_id = _aegis_reviews.order_id AND older.product_id = _aegis_reviews.product_id AND (older.created_at < _aegis_reviews.created_at OR (older.created_at = _aegis_reviews.created_at AND older.id < _aegis_reviews.id)));

DROP INDEX IF EXISTS idx_aegis_reviews_order_product;

CREATE UNIQUE INDEX IF NOT EXISTS idx_aegis_reviews_order_product ON _aegis_reviews (order_id, product_id);

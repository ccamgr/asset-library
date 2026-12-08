import assert from "node:assert/strict";
import { createServer } from "vite";
import react from "@vitejs/plugin-react";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

globalThis.window = {};
const server = await createServer({ configFile: false, plugins: [react()], server: { middlewareMode: true, hmr: false, ws: false }, optimizeDeps: { noDiscovery: true, include: [] }, appType: "custom" });
try {
  const { invoke } = await server.ssrLoadModule("/src/lib/api.ts");
  const first = await invoke("get_asset_detail", { assetId: "demo-1" });
  const second = await invoke("get_asset_detail", { assetId: "demo-2" });
  const candidates = await invoke("list_duplicate_candidates", { assetId: first.id });
  assert.ok(candidates.some((item) => item.id === second.id));
  const { MergeAssetsDialog } = await server.ssrLoadModule("/src/components/MergeAssetsDialog.tsx");
  const html = renderToStaticMarkup(React.createElement(MergeAssetsDialog, { first, second, tags: await invoke("list_tags"), categories: await invoke("list_categories"), busy: false, error: null, onClose() {}, onSubmit() {} }));
  for (const label of ["ベースにするアセット", "アセット名", "商品URL", "カバー画像", "残すファイル", "残す関連アセット", "統合する"]) assert.ok(html.includes(label), `missing ${label}`);
  const items = [first, second];
  const request = {
    targetId: first.id, sourceId: second.id, targetUpdatedAt: first.updatedAt, sourceUpdatedAt: second.updatedAt,
    title: "Merged", creator: first.creator, productUrl: first.productUrl, note: first.note,
    categoryId: first.categories[0]?.id ?? null, coverAssetId: null,
    tagIds: [...new Set(items.flatMap((asset) => asset.tags.map((tag) => tag.id)))],
    fileIds: items.flatMap((asset) => asset.files.map((file) => file.id)),
    observedFileIds: items.flatMap((asset) => asset.files.map((file) => file.id)),
    observedTagIds: items.flatMap((asset) => asset.tags.map((tag) => `${asset.id}\0${tag.id}`)),
    observedCategoryIds: items.flatMap((asset) => asset.categories.map((category) => `${asset.id}\0${category.id}`)),
    observedMetadata: items.map(({ id, title, creator, productUrl, note, coverSourcePath }) => ({ id, title, creator, productUrl, note, coverSourcePath })),
    observedRelations: [], relations: [],
  };
  await invoke("update_asset", { request: { id: second.id, title: "Changed" } });
  await assert.rejects(invoke("merge_duplicate_assets", { request }), /変更されました/);
  await invoke("update_asset", { request: { id: second.id, title: second.title } });
  await invoke("merge_duplicate_assets", { request });
  const merged = await invoke("get_asset_detail", { assetId: first.id });
  assert.equal(merged.title, "Merged");
  assert.equal(merged.files.length, 2);
  await assert.rejects(invoke("get_asset_detail", { assetId: second.id }));
  process.stdout.write("Mock duplicate merge passed\n");
} finally {
  await server.close();
}

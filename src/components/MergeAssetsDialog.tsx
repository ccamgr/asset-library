import { useEffect, useRef, useState } from "react";
import type { Category, Detail, Relation, Tag } from "../types";
import { AssetLabels } from "./AssetLabels";
import { CoverPreview } from "./CoverPreview";
import { X } from "lucide-react";

export type MergeSelection = {
  targetId: string; sourceId: string; targetUpdatedAt: number; sourceUpdatedAt: number; title: string; creator: string | null;
  productUrl: string | null; note: string | null; categoryId: string | null;
  coverAssetId: string | null; tagIds: string[]; fileIds: string[]; observedFileIds: string[];
  relations: { assetId: string; relationType: string; direction: string }[];
  observedTagIds: string[]; observedCategoryIds: string[]; observedRelations: { assetId: string; relationType: string; direction: string }[];
  observedMetadata: { id: string; title: string; creator: string | null; productUrl: string | null; note: string | null; coverSourcePath: string | null }[];
};

type Props = {
  first: Detail; second: Detail; tags: Tag[]; categories: Category[];
  busy: boolean; error: string | null; onClose(): void; onSubmit(selection: MergeSelection): void;
};

const relationKey = (relation: Relation) => `${relation.direction}\u0000${relation.relationType}\u0000${relation.assetId}`;
const uniqueBy = <T,>(items: T[], key: (item: T) => string): T[] => [...new Map(items.map((item) => [key(item), item])).values()];

export function MergeAssetsDialog({ first, second, tags, categories, busy, error, onClose, onSubmit }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [baseId, setBaseId] = useState(first.id);
  const [confirming, setConfirming] = useState(false);
  const [title, setTitle] = useState(first.title);
  const [creator, setCreator] = useState(first.creator ?? "");
  const [url, setUrl] = useState(first.productUrl ?? "");
  const [note, setNote] = useState([first.note, second.note].filter((value, index, values) => value && values.indexOf(value) === index).join("\n\n"));
  const [categoryIds, setCategoryIds] = useState(first.categories.map((item) => item.id));
  const [coverId, setCoverId] = useState(first.coverSourcePath ? first.id : "");
  const [tagIds, setTagIds] = useState([...new Set([...first.tags, ...second.tags].map((item) => item.id))]);
  const files = [...first.files.map((file) => ({ ...file, owner: first.title })), ...second.files.map((file) => ({ ...file, owner: second.title }))];
  const [fileIds, setFileIds] = useState(files.map((file) => file.id));
  const relations = uniqueBy([...first.relations, ...second.relations].filter((item) => item.assetId !== first.id && item.assetId !== second.id), relationKey);
  const [relationKeys, setRelationKeys] = useState(relations.map(relationKey));

  useEffect(() => { dialog.current?.showModal(); }, []);
  const toggle = (values: string[], value: string) => values.includes(value) ? values.filter((item) => item !== value) : [...values, value];
  const selectBase = (id: string) => {
    const asset = id === first.id ? first : second;
    setBaseId(id); setTitle(asset.title); setCreator(asset.creator ?? ""); setUrl(asset.productUrl ?? "");
    setCategoryIds(asset.categories.map((item) => item.id)); setCoverId(asset.coverSourcePath ? id : "");
  };
  const submit = () => {
    const target = baseId === first.id ? first : second;
    const source = baseId === first.id ? second : first;
    onSubmit({ targetId: target.id, sourceId: source.id, targetUpdatedAt: target.updatedAt, sourceUpdatedAt: source.updatedAt, title: title.trim(), creator: creator.trim() || null, productUrl: url.trim() || null, note: note.trim() || null, categoryId: categoryIds[0] ?? null, coverAssetId: coverId || null, tagIds, fileIds, observedFileIds: files.map((file) => file.id), observedTagIds: [first, second].flatMap((asset) => asset.tags.map((item) => `${asset.id}\u0000${item.id}`)), observedCategoryIds: [first, second].flatMap((asset) => asset.categories.map((item) => `${asset.id}\u0000${item.id}`)), observedMetadata: [first, second].map(({ id, title, creator, productUrl, note, coverSourcePath }) => ({ id, title, creator, productUrl, note, coverSourcePath })), observedRelations: relations.map(({ assetId, relationType, direction }) => ({ assetId, relationType, direction })), relations: relations.filter((item) => relationKeys.includes(relationKey(item))).map(({ assetId, relationType, direction }) => ({ assetId, relationType, direction })) });
  };
  return <dialog ref={dialog} className="merge-dialog" aria-labelledby="merge-dialog-title" onChangeCapture={() => setConfirming(false)} onCancel={(event) => { event.preventDefault(); if (!busy) onClose(); }}>
    <div className="dialog-head"><h1 id="merge-dialog-title">アセットを統合</h1><button className="icon-button" type="button" disabled={busy} aria-label="閉じる" onClick={onClose}><X aria-hidden="true" size={20} /></button></div>
    <div inert={busy}>
    <fieldset><legend>ベースにするアセット</legend>{[first, second].map((asset) => <label className="check" key={asset.id}><input type="radio" name="merge-base" checked={baseId === asset.id} onChange={() => selectBase(asset.id)} />{asset.title}</label>)}</fieldset>
    <p className="hint">ベースの名前・作者・URL・カテゴリ・カバー画像を初期値として使います。ベースを切り替えると、これらの入力は置き換わります。</p>
    <label>アセット名<input value={title} onChange={(event) => setTitle(event.target.value)} /></label>
    <label>作者<input value={creator} onChange={(event) => setCreator(event.target.value)} /></label>
    <label>商品URL<input value={url} onChange={(event) => setUrl(event.target.value)} /></label>
    <label>メモ<textarea value={note} onChange={(event) => setNote(event.target.value)} /></label>
    <AssetLabels tags={tags.filter((tag) => first.tags.some((item) => item.id === tag.id) || second.tags.some((item) => item.id === tag.id))} categories={categories} tagIds={tagIds} categoryIds={categoryIds} setTagIds={setTagIds} setCategoryIds={setCategoryIds} />
    <fieldset><legend>カバー画像</legend>{[first, second].filter((item) => item.coverSourcePath).map((item) => <div key={item.id}><label className="check"><input type="radio" name="merge-cover" checked={coverId === item.id} onChange={() => setCoverId(item.id)} />{item.title}</label><CoverPreview fallbackPath={item.coverPath} status={item.title} /></div>)}<label className="check"><input type="radio" name="merge-cover" checked={!coverId} onChange={() => setCoverId("")} />なし</label></fieldset>
    <fieldset><legend>残すファイル</legend>{files.map((file) => <label className="check" key={file.id}><input type="checkbox" checked={fileIds.includes(file.id)} onChange={() => setFileIds(toggle(fileIds, file.id))} />{file.originalFilename}（{file.owner}）</label>)}</fieldset>
    <fieldset><legend>残す関連アセット</legend>{relations.map((item) => <label className="check" key={relationKey(item)}><input type="checkbox" checked={relationKeys.includes(relationKey(item))} onChange={() => setRelationKeys(toggle(relationKeys, relationKey(item)))} />{item.title}（{item.relationType}・{item.direction === "incoming" ? "受信" : "送信"}）</label>)}</fieldset>
    </div>
    {error && <p role="alert">{error}</p>}
    {confirming && <p>選択した内容で統合し、ベースではないアセットを一覧から削除します。</p>}
    <div className="text-dialog__actions"><button className="secondary" type="button" disabled={busy} onClick={() => confirming ? setConfirming(false) : onClose()}>{confirming ? "戻る" : "キャンセル"}</button><button className="primary" type="button" disabled={busy || !title.trim()} onClick={() => confirming ? submit() : setConfirming(true)}>{confirming ? "統合を確定" : "統合する"}</button></div>
  </dialog>;
}

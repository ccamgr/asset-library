import { useCallback, useEffect, useRef, useState } from "react";
import { open } from "./lib/dialog";
import { invoke, listen } from "./lib/api";
import { useContextMenu } from "./lib/context-menu";
import { openTextDialog } from "./lib/text-dialog";
import { confirmDialog } from "./lib/confirm-dialog";
import { appendPath, directoryOf } from "./lib/utils";
import { AssetDialog } from "./components/AssetDialog";
import { AssetEditDialog } from "./components/AssetEditDialog";
import { MergeAssetsDialog, type MergeSelection } from "./components/MergeAssetsDialog";
import { LegacyImportDialog } from "./components/LegacyImportDialog";
import { SetupScreen } from "./components/SetupScreen";
import { LibraryPane } from "./components/LibraryPane";
import { AssetSidebar } from "./components/AssetSidebar";
import { AssetDetailPane } from "./components/AssetDetailPane";
import { SettingsDialog } from "./components/SettingsDialog";
import { ToastStack } from "./components/ToastStack";
import { Pencil, Trash2 } from "lucide-react";
import type {
  Asset,
  Category,
  Detail,
  LibraryViewSize,
  LegacyImportProgress,
  LegacyImportComplete,
  BoothMetadataRefreshProgress,
  BoothMetadataRefreshComplete,
  Status,
  Tag,
} from "./types";

const ASSET_PAGE_SIZE = 100;
const LIBRARY_VIEW_SIZE_KEY = "asset-library.library-view-size";

const storedLibraryViewSize = (): LibraryViewSize => {
  const value = localStorage.getItem(LIBRARY_VIEW_SIZE_KEY);
  return value === "medium" || value === "small" ? value : "large";
};

function App() {
  const [status, setStatus] = useState<Status | null>(null);
  const [storagePath, setStoragePath] = useState("");
  const [backupPath, setBackupPath] = useState("");
  const [databasePath, setDatabasePath] = useState("");
  const [assets, setAssets] = useState<Asset[]>([]);
  const [tags, setTags] = useState<Tag[]>([]);
  const [categories, setCategories] = useState<Category[]>([]);
  const [selected, setSelected] = useState<Detail | null>(null);
  const [query, setQuery] = useState("");
  const [tagFilterIds, setTagFilterIds] = useState<string[]>([]);
  const [tagSearch, setTagSearch] = useState("");
  const [categoryFilter, setCategoryFilter] = useState<string | null>(null);
  const [libraryViewSize, setLibraryViewSize] = useState<LibraryViewSize>(
    storedLibraryViewSize,
  );
  const [legacyProgress, setLegacyProgress] =
    useState<LegacyImportProgress | null>(null);
  const [legacyImportNotice, setLegacyImportNotice] = useState<string | null>(
    null,
  );
  const [boothMetadataRefreshProgress, setBoothMetadataRefreshProgress] =
    useState<BoothMetadataRefreshProgress | null>(null);
  const [boothMetadataRefreshNotice, setBoothMetadataRefreshNotice] =
    useState<string | null>(null);
  const [assetDialogOpen, setAssetDialogOpen] = useState(false);
  const [assetEditDialogOpen, setAssetEditDialogOpen] = useState(false);
  const [mergeCandidate, setMergeCandidate] = useState<Detail | null>(null);
  const [mergeError, setMergeError] = useState<string | null>(null);
  const [legacyImportOpen, setLegacyImportOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [setupOpen, setSetupOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [hasMoreAssets, setHasMoreAssets] = useState(false);
  const assetRequest = useRef(0);
  const filtersRef = useRef({ query: "", tagIds: [] as string[], categoryId: null as string | null });
  const thumbnailRefreshTimer = useRef<number | null>(null);

  const reportFailure = (reason: unknown) => setError(String(reason));
  useEffect(() => {
    if (!message) return;
    const timer = window.setTimeout(() => setMessage(null), 4_500);
    return () => window.clearTimeout(timer);
  }, [message]);
  const updateLibraryViewSize = (size: LibraryViewSize) => {
    setLibraryViewSize(size);
    localStorage.setItem(LIBRARY_VIEW_SIZE_KEY, size);
  };

  const loadAssets = useCallback(async (
    search: string,
    tagIds: string[],
    categoryId: string | null,
    offset = 0,
    append = false,
  ) => {
    const request = ++assetRequest.current;
    const nextAssets = await invoke<Asset[]>("list_assets", {
      query: search,
      tagIds,
      categoryId,
      limit: ASSET_PAGE_SIZE,
      offset,
    });
    if (request === assetRequest.current) {
      setAssets((current) => append ? [...current, ...nextAssets] : nextAssets);
      setHasMoreAssets(nextAssets.length === ASSET_PAGE_SIZE);
    }
  }, []);
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listen<BoothMetadataRefreshComplete>("booth-metadata-refresh-complete", (event) => {
      setBoothMetadataRefreshProgress(null);
      const { result, error: refreshError } = event.payload;
      if (refreshError) {
        setError(refreshError);
        return;
      }
      if (!result) return;
      const visibleFailures = result.failures.slice(0, 3);
      const failures = visibleFailures.length
        ? `（失敗: ${visibleFailures.map((item) => `${item.title}: ${item.reason}`).join(" / ")}${result.failures.length > visibleFailures.length ? ` / ほか${result.failures.length - visibleFailures.length}件` : ""}）`
        : "";
      setBoothMetadataRefreshNotice(
        `${result.updated}件のBOOTHメタデータを再取得しました${failures}`,
      );
      void refresh().catch(reportFailure);
    }).then((stop) => {
      unlisten = stop;
    });
    return () => unlisten?.();
  }, []);
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listen<BoothMetadataRefreshProgress>("booth-metadata-refresh-started", (event) => {
      setBoothMetadataRefreshNotice(null);
      setBoothMetadataRefreshProgress(event.payload);
    }).then((stop) => {
      unlisten = stop;
    });
    return () => unlisten?.();
  }, []);
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listen<BoothMetadataRefreshProgress>("booth-metadata-refresh-progress", (event) =>
      setBoothMetadataRefreshProgress(event.payload),
    ).then((stop) => {
      unlisten = stop;
    });
    return () => unlisten?.();
  }, []);

  const refresh = async () => {
    const next = await invoke<Status>("get_library_status");
    setStatus(next);
    setStoragePath(next.assetStoragePath ?? next.defaultAssetStoragePath);
    setBackupPath(next.databaseBackupPath ?? next.defaultDatabaseBackupPath);
    setDatabasePath(directoryOf(next.databasePath ?? next.defaultDatabasePath));
    if (!next.initialized) return;
    const [, nextTags, nextCategories] =
      await Promise.all([
        loadAssets(query, tagFilterIds, categoryFilter),
        invoke<Tag[]>("list_tags"),
        invoke<Category[]>("list_categories"),
      ]);
    setTags(nextTags);
    setCategories(nextCategories);
  };
  const select = async (id: string | null) => {
    if (!id) {
      setSelected(null);
      return;
    }
    const next = await invoke<Detail>("get_asset_detail", { assetId: id });
    setSelected(next);
  };
  useEffect(() => {
    void refresh().catch((reason: unknown) => setError(String(reason)));
  }, []);
  useEffect(() => {
    filtersRef.current = { query, tagIds: tagFilterIds, categoryId: categoryFilter };
    const timer = window.setTimeout(() => {
      void loadAssets(query, tagFilterIds, categoryFilter).catch(reportFailure);
    }, 180);
    return () => window.clearTimeout(timer);
  }, [categoryFilter, loadAssets, query, tagFilterIds]);
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listen<string>("thumbnail-cache-updated", () => {
      if (thumbnailRefreshTimer.current) window.clearTimeout(thumbnailRefreshTimer.current);
      thumbnailRefreshTimer.current = window.setTimeout(() => {
        const filters = filtersRef.current;
        void loadAssets(filters.query, filters.tagIds, filters.categoryId).catch(reportFailure);
      }, 160);
    }).then((stop) => {
      unlisten = stop;
    });
    return () => {
      unlisten?.();
      if (thumbnailRefreshTimer.current) window.clearTimeout(thumbnailRefreshTimer.current);
    };
  }, [loadAssets]);
  const loadMoreAssets = async () => {
    setBusy(true);
    try {
      await loadAssets(query, tagFilterIds, categoryFilter, assets.length, true);
    } catch (reason) {
      reportFailure(reason);
    } finally {
      setBusy(false);
    }
  };
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listen<LegacyImportComplete>("legacy-import-complete", (event) => {
      setLegacyProgress(null);
      const { result, error: importError } = event.payload;
      if (importError) {
        setError(importError);
        return;
      }
      if (!result) return;
      const failures = result.failures.length
        ? `（失敗: ${result.failures.map((item) => `${item.sourceFilename}: ${item.reason}`).join(" / ")}）`
        : "";
      setLegacyImportNotice(
        `${result.imported.length}件を旧形式ZIPから登録しました${failures}`,
      );
      void refresh()
        .then(async () => {
          if (result.imported[0]) await select(result.imported[0].assetId);
        })
        .catch(reportFailure);
    }).then((stop) => {
      unlisten = stop;
    });
    return () => unlisten?.();
  }, []);
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listen<LegacyImportProgress>("legacy-import-progress", (event) =>
      setLegacyProgress(event.payload),
    ).then((stop) => {
      unlisten = stop;
    });
    return () => unlisten?.();
  }, []);
  useEffect(() => {
    const showUnhandledError = (event: PromiseRejectionEvent) => {
      event.preventDefault();
      setError(String(event.reason));
    };
    window.addEventListener("unhandledrejection", showUnhandledError);
    return () =>
      window.removeEventListener("unhandledrejection", showUnhandledError);
  }, []);

  const chooseDirectory = async (
    title: string,
    set: (path: string) => void,
  ) => {
    try {
      const result = await open({ directory: true, multiple: false, title });
      if (typeof result === "string") set(result);
    } catch (reason) {
      reportFailure(reason);
    }
  };
  const initialize = async () => {
    setBusy(true);
    try {
      await invoke("initialize_library", {
        request: {
          assetStoragePath: storagePath,
          databaseBackupPath: backupPath,
          databasePath: appendPath(databasePath, "library.db"),
        },
      });
      await refresh();
      setSetupOpen(false);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  };
  const addEntity = (kind: "tag" | "category") =>
    openTextDialog({
      title: `${kind === "tag" ? "タグ" : "カテゴリー"}を追加`,
      label: "名前",
      initialValue: "",
      confirmLabel: "追加",
      onError: reportFailure,
      onSubmit: async (name) => {
        await invoke(kind === "tag" ? "create_tag" : "create_category", {
          request: { name, color: null },
        });
        await refresh();
      },
    });
  const contextMenuItems = useCallback(
    (event: MouseEvent) => {
      const target = event.target instanceof HTMLElement ? event.target : null;
      const tagRow = target?.closest<HTMLElement>(
        ".tag-filter-row[data-tag-id]",
      );
      if (tagRow?.dataset.tagId) {
        const tag = tags.find((item) => item.id === tagRow.dataset.tagId);
        if (tag)
          return [
            {
              label: "名前を変更",
              run: () =>
                openTextDialog({
                  title: "タグ名を変更",
                  label: "タグ名",
                  initialValue: tag.name,
                  confirmLabel: "変更",
                  onError: reportFailure,
                  onSubmit: async (name) => {
                    await invoke("rename_tag", {
                      request: { id: tag.id, name },
                    });
                    await refresh();
                  },
                }),
            },
            {
              label: `タグ「${tag.name}」を削除`,
              icon: <Trash2 aria-hidden="true" size={18} />,
              destructive: true,
              run: async () => {
                if (
                  !(await confirmDialog(
                    "タグを削除",
                    `タグ「${tag.name}」を削除しますか？`,
                  ))
                )
                  return;
                setBusy(true);
                try {
                  await invoke("delete_tag", { tagId: tag.id });
                  setTagFilterIds((current) =>
                    current.filter((id) => id !== tag.id),
                  );
                  await refresh();
                } catch (reason) {
                  setError(String(reason));
                } finally {
                  setBusy(false);
                }
              },
            },
          ];
      }
      const categoryRow = target?.closest<HTMLElement>(
        ".category-filter-row[data-category-id]",
      );
      if (categoryRow?.dataset.categoryId) {
        const category = categories.find(
          (item) => item.id === categoryRow.dataset.categoryId,
        );
        if (category)
          return [
            {
              label: `カテゴリー「${category.name}」を削除`,
              icon: <Trash2 aria-hidden="true" size={18} />,
              destructive: true,
              run: async () => {
                if (
                  !(await confirmDialog(
                    "カテゴリーを削除",
                    `カテゴリー「${category.name}」を削除しますか？`,
                  ))
                )
                  return;
                setBusy(true);
                try {
                  await invoke("delete_category", { categoryId: category.id });
                  if (categoryFilter === category.id) setCategoryFilter(null);
                  await refresh();
                } catch (reason) {
                  setError(String(reason));
                } finally {
                  setBusy(false);
                }
              },
            },
          ];
      }
      const card = target?.closest(".asset-card");
      if (card) {
        const index = Array.from(
          document.querySelectorAll(".asset-card"),
        ).indexOf(card);
        const asset = assets[index];
        if (asset)
          return [
            {
              label: `「${asset.title}」を編集`,
              icon: <Pencil aria-hidden="true" size={18} />,
              run: async () => {
                await select(asset.id);
                setAssetEditDialogOpen(true);
              },
            },
            {
              label: `「${asset.title}」を削除`,
              icon: <Trash2 aria-hidden="true" size={18} />,
              destructive: true,
              run: async () => {
                if (
                  !(await confirmDialog(
                    "アセットを削除",
                    `アセット「${asset.title}」と保存ファイルを削除しますか？`,
                  ))
                )
                  return;
                setBusy(true);
                try {
                  await invoke("delete_asset", { assetId: asset.id });
                  if (selected?.id === asset.id) setSelected(null);
                  await refresh();
                } catch (reason) {
                  setError(String(reason));
                } finally {
                  setBusy(false);
                }
              },
            },
          ];
      }
      return null;
    },
    [assets, categories, categoryFilter, selected?.id, tags],
  );
  useContextMenu(contextMenuItems);
  const openLegacyImportFromSettings = useCallback(
    () => setLegacyImportOpen(true),
    [],
  );

  if (!status) return <main className="loading">読み込み中…</main>;
  if (!status.initialized || setupOpen)
    return (
      <>
        <SetupScreen
          storagePath={storagePath}
          backupPath={backupPath}
          databasePath={databasePath}
          busy={busy}
          onChooseStorage={() =>
            void chooseDirectory("アセット保存先", setStoragePath)
          }
          onChooseBackup={() =>
            void chooseDirectory("DBバックアップ先", setBackupPath)
          }
          onChooseDatabase={() =>
            void chooseDirectory("DB本体の保存先", setDatabasePath)
          }
          onInitialize={() => void initialize()}
          onCancel={status.initialized ? () => setSetupOpen(false) : undefined}
        />
        <ToastStack
          message={message}
          error={error}
          legacyProgress={null}
          legacyImportNotice={null}
          boothMetadataRefreshProgress={null}
          boothMetadataRefreshNotice={null}
          onDismissMessage={() => setMessage(null)}
          onDismissError={() => setError(null)}
          onDismissLegacyNotice={() => undefined}
          onDismissBoothMetadataRefreshNotice={() => undefined}
        />
      </>
    );

  return (
    <div className="app-root">
      <main className="app-shell">
        <AssetSidebar
          tags={tags}
          categories={categories}
          categoryFilter={categoryFilter}
          tagFilterIds={tagFilterIds}
          tagSearch={tagSearch}
          busy={busy}
          onOpenAssetDialog={() => setAssetDialogOpen(true)}
          onOpenSettings={() => setSettingsOpen(true)}
          onAddEntity={(kind) => void addEntity(kind)}
          onCategoryFilter={setCategoryFilter}
          onTagFilterIds={setTagFilterIds}
          onTagSearch={setTagSearch}
        />
        <LibraryPane
          status={status}
          assets={assets}
          selectedId={selected?.id ?? null}
          query={query}
          viewSize={libraryViewSize}
          busy={busy}
          hasMoreAssets={hasMoreAssets}
          setQuery={setQuery}
          onSelect={(id) => void select(id).catch(reportFailure)}
          onLoadMore={() => void loadMoreAssets()}
        />
        <AssetDetailPane
          detail={selected}
          busy={busy}
          onError={reportFailure}
          onMerge={async (id) => {
            setBusy(true);
            setMergeError(null);
            try { setMergeCandidate(await invoke<Detail>("get_asset_detail", { assetId: id })); }
            catch (error) { reportFailure(error); }
            finally { setBusy(false); }
          }}
          onClose={() => setSelected(null)}
          onEdit={() => setAssetEditDialogOpen(true)}
          onRevealDirectory={async (assetId) => {
            setBusy(true);
            try {
              await invoke("reveal_asset_directory", { assetId });
            } catch (reason) {
              reportFailure(reason);
            } finally {
              setBusy(false);
            }
          }}
          onOpenFile={async (fileId) => {
            setBusy(true);
            try {
              await invoke("open_asset_file", { fileId });
            } catch (reason) {
              reportFailure(reason);
            } finally {
              setBusy(false);
            }
          }}
          onUrl={async (url) => {
            setBusy(true);
            try {
              await invoke("open_external_url", { url });
            } catch (reason) {
              reportFailure(reason);
            } finally {
              setBusy(false);
            }
          }}
          onSelect={(id) => void select(id).catch(reportFailure)}
          onDeleteAsset={async () => {
            if (!(await confirmDialog("アセットを削除", "アセットと保存ファイルを削除しますか？"))) return;
            if (!selected) return;
            setBusy(true);
            try {
              await invoke("delete_asset", { assetId: selected.id });
              setSelected(null);
              await refresh();
            } catch (reason) {
              reportFailure(reason);
            } finally {
              setBusy(false);
            }
          }}
        />
      </main>
      <ToastStack
        message={message}
        error={error}
        legacyProgress={legacyProgress}
        legacyImportNotice={legacyImportNotice}
        boothMetadataRefreshProgress={boothMetadataRefreshProgress}
        boothMetadataRefreshNotice={boothMetadataRefreshNotice}
        onDismissMessage={() => setMessage(null)}
        onDismissError={() => setError(null)}
        onDismissLegacyNotice={() => setLegacyImportNotice(null)}
        onDismissBoothMetadataRefreshNotice={() => setBoothMetadataRefreshNotice(null)}
      />
      {selected && mergeCandidate && <MergeAssetsDialog first={selected} second={mergeCandidate} tags={tags} categories={categories} busy={busy} error={mergeError} onClose={() => setMergeCandidate(null)} onSubmit={async (selection: MergeSelection) => {
        setBusy(true);
        setMergeError(null);
        let merged = false;
        try {
          const cleanupFailures = await invoke<string[]>("merge_duplicate_assets", { request: selection });
          merged = true;
          setMergeCandidate(null);
          await refresh();
          await select(selection.targetId);
          setMessage("アセットを統合しました");
          if (cleanupFailures.length) setError(`統合は完了しましたが、不要ファイルを削除できませんでした: ${cleanupFailures.join(" / ")}`);
        } catch (error) {
          if (merged) { setSelected(null); setError(`統合は完了しましたが、表示を更新できませんでした: ${String(error)}`); }
          else setMergeError(String(error));
        }
        finally { setBusy(false); }
      }} />}
      {assetDialogOpen && (
        <AssetDialog
          tags={tags}
          categories={categories}
          onClose={() => setAssetDialogOpen(false)}
          onError={reportFailure}
          onDone={async (id, text) => {
            setAssetDialogOpen(false);
            setMessage(text);
            await refresh();
            await select(id);
          }}
        />
      )}
      {assetEditDialogOpen && selected && (
        <AssetEditDialog
          asset={selected}
          tags={tags}
          categories={categories}
          onClose={() => setAssetEditDialogOpen(false)}
          onError={reportFailure}
          onAddTag={() => addEntity("tag")}
          onDone={async (text) => {
            setAssetEditDialogOpen(false);
            setMessage(text);
            await refresh();
            await select(selected.id);
          }}
        />
      )}
      {legacyImportOpen && (
        <LegacyImportDialog
          tags={tags}
          categories={categories}
          onClose={() => setLegacyImportOpen(false)}
          onError={reportFailure}
          onStarted={(total) => setLegacyProgress({ completed: 0, total })}
        />
      )}
      {settingsOpen && <SettingsDialog onClose={() => setSettingsOpen(false)} onOpenLegacyImport={openLegacyImportFromSettings} onError={reportFailure} onMessage={setMessage} onReconfigureLibrary={() => setSetupOpen(true)} libraryViewSize={libraryViewSize} onLibraryViewSizeChange={updateLibraryViewSize} />}
    </div>
  );
}

export default App;

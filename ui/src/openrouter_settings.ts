import {
  CURATED_OPENROUTER_MODEL_CATALOG,
  DEFAULT_ENABLED_OPENROUTER_MODELS,
} from "./catalogs.ts";
import {
  attachFloatingPopoverEvents,
  hideQuotaPopover,
  hideQuotaPopoverIfInside,
} from "./codex_limits.ts";
import { el, type TooltipController } from "./dom.ts";
import {
  buildOpenRouterChipTooltip,
  buildPopoverNodes,
  computeCatalogSig,
  findCatalogModel,
  getZdrPolicyPopoverLines,
  hasColonModifier,
  shortLabelFromSlug,
} from "./openrouter_catalog.ts";
import { createOpenRouterLimitsView } from "./openrouter_limits.ts";
import { createOpenRouterSearchTray } from "./openrouter_search_tray.ts";
import {
  dedupeNormalizedModelIds,
  normalizeOpenRouterConfigModelId,
} from "./placeholder_models.ts";
import {
  createApiKeySection,
  createModelChipStrip,
  type ApiKeyProviderActions,
  type ModelChipItem,
} from "./provider_card.ts";
import type { AppState, OpenRouterAccountPatch, OpenRouterModelInfo, RedactedOpenRouterAccountConfig } from "./types.ts";

export const OPENROUTER_KEY_PORTAL_URL = "https://openrouter.ai/keys";
export const OPENROUTER_KEY_PORTAL_DISPLAY = "openrouter.ai/keys";

export const ZDR_SUBTITLE_OFF = "Standard & ZDR endpoints";
export const ZDR_SUBTITLE_ON = "Enforces ZDR on requests \u00b7 blocks non-ZDR models";

export interface OpenRouterSettingsActions extends ApiKeyProviderActions {
  onToggleZdr: (enabled: boolean) => void;
  onRefreshCatalog: () => void;
  onSaveOpenRouterAccounts: (accounts: OpenRouterAccountPatch[]) => Promise<boolean>;
  onTestOpenRouterModel: (accountId: string, model: string) => Promise<{ ok: boolean; latency_ms?: number | null; message: string }>;
  onTestOpenRouterConnection?: (args: import("./types.ts").TestConnectionArgs) => Promise<{ ok: boolean; message: string }>;
}

export interface OpenRouterSettingsController {
  root: HTMLElement;
  update: (state: AppState, writeBusy: boolean) => void;
  clearKeyInputDom: () => void;
  focusKeyInput: () => void;
  closeTray: () => void;
  destroy: () => void;
}

export function createOpenRouterSettingsCard(
  actions: OpenRouterSettingsActions,
  tooltip: TooltipController,
): OpenRouterSettingsController {
  const freeTierTag = el("span", "tag tag-brand tag-xs");
  freeTierTag.hidden = true;

  const keySection = createApiKeySection({
    provider: "openrouter",
    title: "OpenRouter",
    inputId: "openrouter-api-key",
    inputLabel: "OpenRouter API key",
    unconfiguredPlaceholder: "Paste OpenRouter API key (sk-or-v1-\u2026)",
    replacePlaceholder: "Paste new OpenRouter API key",
    confirmClearPrompt: "Remove stored OpenRouter API key?",
    configuredFallbackText: "Key saved",
    keyPortalUrl: OPENROUTER_KEY_PORTAL_URL,
    keyPortalDisplay: OPENROUTER_KEY_PORTAL_DISPLAY,
    getKeyVisibility: "when-editing",
    feedbackTarget: "split-inline-and-line",
    headerExtras: [freeTierTag],
    onOpenExternalUrl: actions.onOpenExternalUrl,
    onDraftChange: actions.onDraftChange,
    onOpenKeyEdit: actions.onOpenKeyEdit,
    onCancelKeyEdit: actions.onCancelKeyEdit,
    onSaveKey: actions.onSaveKey,
    onTestConnection: actions.onTestConnection,
    onToggleClearConfirm: actions.onToggleClearConfirm,
    onCancelClear: actions.onCancelClear,
    onClearKey: actions.onClearKey,
  });
  const card = keySection.root;

  // Unconfigured helper note
  const unconfiguredNoteEl = el(
    "div",
    "status-line",
    "Save an OpenRouter API key to activate 6 curated frontier coding models and browse coding-ready models.",
  );
  card.append(unconfiguredNoteEl);

  const accountSection = el("section", "divider openrouter-accounts");
  const accountTitle = el("h3", "prov-title", "Named OpenRouter accounts");
  const accountNote = el("p", "status-line", "Model inference tests may consume provider credits.");
  const accountList = el("div", "provider-accounts-list");
  const addAccount = el("button", "btn btn-secondary", "Add account");
  addAccount.type = "button";
  addAccount.setAttribute("data-openrouter-account-add", "");
  const accountDrafts = new Map<string, { patch: OpenRouterAccountPatch; key: string; feedback: string }>();
  const accountCards = new Map<string, HTMLElement>();
  const accountCollapsed = new Map<string, boolean>();
  const accountConnected = new Map<string, boolean>();
  const renderAccount = (id: string, saved?: RedactedOpenRouterAccountConfig): void => {
    accountCards.get(id)?.remove();
    const draft = accountDrafts.get(id);
    if (!draft) return;
    let isSaved = Boolean(saved);
    const section = el("section", "prov-card provider-account-card");
    section.setAttribute("data-openrouter-account", "");
    section.setAttribute("data-account-id", id);
    section.classList.toggle("is-connected", accountConnected.get(id) === true);
    const collapsed = accountCollapsed.get(id) === true;
    section.classList.toggle("is-collapsed", collapsed);
    const summary = el("div", "prov-collapsed-summary");
    const summaryName = el("strong", null, draft.patch.name || "OpenRouter account");
    const summaryHealth = el("span", "tag", accountConnected.get(id) === true ? "Connected" : "Not tested");
    if (accountConnected.get(id) === true) summaryHealth.classList.add("tag-ok");
    const summaryCount = el("span", "muted", `${draft.patch.enabled_models.length} enabled ${draft.patch.enabled_models.length === 1 ? "model" : "models"}`);
    const toggle = el("button", "btn btn-sm btn-ghost", collapsed ? "Expand" : "Collapse");
    toggle.type = "button";
    toggle.setAttribute("aria-expanded", String(!collapsed));
    toggle.addEventListener("click", () => { accountCollapsed.set(id, !collapsed); renderAccount(id, saved); accountCards.get(id)?.querySelector("button")?.focus(); });
    summary.append(summaryName, summaryHealth, summaryCount, toggle);
    section.append(summary);
    if (collapsed) { accountCards.set(id, section); accountList.append(section); return; }
    const name = el("input", "text-input") as HTMLInputElement;
    name.value = draft.patch.name; name.setAttribute("aria-label", "OpenRouter account name"); name.setAttribute("data-account-name", "");
    const baseUrl = el("input", "text-input") as HTMLInputElement;
    baseUrl.type = "url"; baseUrl.value = draft.patch.base_url; baseUrl.setAttribute("aria-label", "OpenRouter account base URL");
    const key = el("input", "text-input") as HTMLInputElement;
    key.type = "password"; key.value = draft.key; key.setAttribute("aria-label", "OpenRouter account API key"); key.setAttribute("data-account-key", "");
    const models = el("input", "text-input") as HTMLInputElement;
    models.value = draft.patch.enabled_models.join(", "); models.setAttribute("aria-label", "OpenRouter enabled models"); models.setAttribute("data-account-model", "");
    const testModel = el("input", "text-input") as HTMLInputElement;
    testModel.placeholder = "Model ID to test"; testModel.setAttribute("aria-label", "OpenRouter model to test"); testModel.setAttribute("data-account-test-model", "");
    const zdr = el("input") as HTMLInputElement; zdr.type = "checkbox"; zdr.checked = draft.patch.zdr_only;
    const zdrLabel = el("label", null, "Require ZDR"); zdrLabel.append(zdr);
    const status = el("p", "status-line", draft.feedback);
    for (const input of [name, baseUrl, key, models]) input.addEventListener("input", () => {
      draft.patch.name = name.value; draft.patch.base_url = baseUrl.value;
      draft.patch.enabled_models = models.value.split(",").map((m) => m.trim()).filter(Boolean); draft.key = key.value;
      if (accountConnected.get(id)) {
        accountConnected.set(id, false);
        section.classList.remove("is-connected");
        summaryHealth.className = "tag";
        summaryHealth.textContent = "Not tested";
      }
    });
    zdr.addEventListener("change", () => { draft.patch.zdr_only = zdr.checked; });
    const save = el("button", "btn btn-primary", "Save account"); save.type = "button"; save.setAttribute("data-account-save", "");
    save.addEventListener("click", async () => {
      const patch = { ...draft.patch, name: name.value.trim(), base_url: baseUrl.value.trim(), enabled_models: models.value.split(",").map((m) => m.trim()).filter(Boolean), zdr_only: zdr.checked };
      if (!patch.name || !patch.base_url) { draft.feedback = "Name and base URL are required"; status.textContent = draft.feedback; return; }
      if (key.value.trim()) patch.api_key = { set: key.value.trim() };
      const accounts = [...accountDrafts.values()].map((entry) => entry.patch.id === id ? patch : entry.patch);
      const ok = await actions.onSaveOpenRouterAccounts(accounts);
      isSaved = ok;
      draft.feedback = ok ? "Account saved" : "Account could not be saved";
      status.textContent = draft.feedback;
    });
    const creditNote = el("p", "test-credit-note", "Running a model test consumes provider credits.");
    const test = el("button", "btn btn-secondary", "Test model"); test.type = "button"; test.setAttribute("data-account-test", "");
    test.addEventListener("click", async () => {
      const model = testModel.value.trim(); if (!model) { draft.feedback = "Enter a model ID to test"; status.textContent = draft.feedback; return; }
      if (!isSaved || (saved && (name.value.trim() !== saved.name || baseUrl.value.trim() !== saved.base_url || JSON.stringify(models.value.split(",").map((value) => value.trim()).filter(Boolean)) !== JSON.stringify(saved.enabled_models) || zdr.checked !== saved.zdr_only || Boolean(key.value.trim())))) {
        draft.feedback = isSaved ? "Save account changes before testing this model" : "Save this account before testing a model";
        status.textContent = draft.feedback;
        return;
      }
      const result = await actions.onTestOpenRouterModel(id, model);
      draft.feedback = result.latency_ms == null ? result.message : `${result.message} (${result.latency_ms} ms)`;
      status.textContent = draft.feedback;
    });
    const testConnection = el("button", "btn btn-secondary", "Test connection");
    testConnection.type = "button";
    testConnection.addEventListener("click", async () => {
      const result = actions.onTestOpenRouterConnection
        ? await actions.onTestOpenRouterConnection({ provider: "openrouter", account_id: id, base_url: baseUrl.value.trim(), api_key: key.value.trim() || undefined })
        : { ok: false, message: "Connection test unavailable" };
      accountConnected.set(id, result.ok);
      draft.feedback = result.message;
      renderAccount(id, saved);
    });
    const remove = el("button", "btn btn-ghost", "Remove"); remove.type = "button"; remove.setAttribute("data-account-remove", "");
    remove.addEventListener("click", async () => {
      if (isSaved && remove.getAttribute("data-confirm") !== "yes") { remove.setAttribute("data-confirm", "yes"); remove.textContent = "Confirm remove"; status.textContent = `Remove ${draft.patch.name}?`; return; }
      const accounts = [...accountDrafts.values()].filter((entry) => entry.patch.id !== id).map((entry) => entry.patch);
      if (isSaved && !await actions.onSaveOpenRouterAccounts(accounts)) { status.textContent = "Account could not be removed"; return; }
      accountDrafts.delete(id); section.remove(); accountCards.delete(id);
    });
    section.append(name, baseUrl, key, models, zdrLabel, testModel, save, testConnection, test, creditNote, remove, status);
    accountCards.set(id, section); accountList.append(section);
  };
  addAccount.addEventListener("click", () => {
    const id = `openrouter-${Date.now().toString(36)}`;
    const patch: OpenRouterAccountPatch = { id, name: "", base_url: "https://openrouter.ai/api/v1", enabled_models: [], timeout_secs: 120, zdr_only: false };
    accountDrafts.set(id, { patch, key: "", feedback: "" }); renderAccount(id);
  });
  accountSection.classList.add("prov-card");
  accountSection.append(accountTitle, accountNote, accountList, addAccount);
  card.append(accountSection);

  // 6-State Spend & Credit Limit Strip
  const limitsView = createOpenRouterLimitsView();
  card.append(limitsView.root);

  // Tier 3 Zero Data Retention (ZDR) Switch Section
  const zdrSec = el("section", "divider");
  zdrSec.hidden = true;

  const zdrRow = el("div", "or-zdr-row");
  const zdrCopy = el("div", "or-zdr-copy");
  const zdrHead = el("div", "or-zdr-head");
  const zdrLabel = el("span", "or-zdr-label", "Zero Data Retention (ZDR)");
  zdrLabel.id = "or-zdr-label";

  const zdrInfoBtn = el("button", "or-info-btn", "i");
  zdrInfoBtn.type = "button";
  zdrInfoBtn.setAttribute("aria-label", "Zero Data Retention routing details");

  zdrHead.append(zdrLabel, zdrInfoBtn);
  const zdrSub = el("span", "or-zdr-sub", ZDR_SUBTITLE_OFF);
  zdrCopy.append(zdrHead, zdrSub);

  const zdrSwitch = el("button", "ui-switch is-ok");
  zdrSwitch.id = "or-zdr-switch";
  zdrSwitch.type = "button";
  zdrSwitch.setAttribute("role", "switch");
  zdrSwitch.setAttribute("aria-labelledby", "or-zdr-label");
  zdrSwitch.setAttribute("aria-checked", "false");
  zdrSwitch.append(el("span", "ui-switch-thumb"));

  zdrRow.append(zdrCopy, zdrSwitch);
  zdrSec.append(zdrRow);

  const zdrBanner = el("div", "or-zdr-banner");
  zdrBanner.hidden = true;
  const zdrBannerText = el("span", "or-zdr-banner-text");
  zdrBannerText.append(
    el("strong", null, "\u26a0 "),
    "ZDR endpoint list unavailable \u2014 outbound requests still enforce ZDR",
  );
  const zdrBannerRetryBtn = el("button", "btn btn-sm", "Retry");
  zdrBannerRetryBtn.type = "button";
  zdrBannerRetryBtn.addEventListener("click", () => {
    actions.onRefreshCatalog();
  });
  zdrBanner.append(zdrBannerText, zdrBannerRetryBtn);
  zdrSec.append(zdrBanner);

  const zdrStaleNote = el(
    "div",
    "status-line warn",
    "ZDR endpoint list stale \u2014 outbound requests still enforce ZDR",
  );
  zdrStaleNote.hidden = true;
  zdrSec.append(zdrStaleNote);
  card.append(zdrSec);

  // Enabled Models & Option A+ Inline Search Section
  const catalogSyncBtn = el("button", "or-refresh-btn", "\u21bb");
  catalogSyncBtn.type = "button";
  catalogSyncBtn.title = "Refresh OpenRouter model catalog & ZDR endpoints";
  catalogSyncBtn.setAttribute("aria-label", "Refresh OpenRouter model catalog");
  catalogSyncBtn.addEventListener("click", () => {
    actions.onRefreshCatalog();
  });

  const zdrChipWarnEl = el("div", "status-line warn");
  zdrChipWarnEl.setAttribute("role", "status");
  zdrChipWarnEl.hidden = true;

  const catalogNoteEl = el("div", "status-line");
  catalogNoteEl.setAttribute("role", "status");
  catalogNoteEl.hidden = true;

  const searchTray = createOpenRouterSearchTray({
    scrollRoot: card,
    onToggleModel: (modelId) => actions.onToggleModel(modelId),
    onEnableZdr: () => actions.onToggleZdr(true),
    onRefreshCatalog: () => actions.onRefreshCatalog(),
  });

  let currentEnabledSet: ReadonlySet<string> = new Set();

  const chipStripCtrl = createModelChipStrip({
    ariaLabel: "Enabled OpenRouter models",
    tooltip,
    countClass: "sec-count num",
    initialCountText: `${DEFAULT_ENABLED_OPENROUTER_MODELS.length} enabled`,
    feedbackPlacement: "count",
    headerRightExtras: [catalogSyncBtn],
    belowChipsSlot: zdrChipWarnEl,
    footerSlot: [catalogNoteEl, searchTray.root],
    onToggleModel: (modelId) => actions.onToggleModel(modelId),
    onAddCustomModel: (modelId) => {
      if (!currentEnabledSet.has(modelId)) {
        actions.onToggleModel(modelId);
      }
    },
    customModelPlaceholder: "Add custom model ID (e.g. org/model)",
    onRestoreDefaultModels: () => actions.onRestoreDefaultModels(),
  });
  chipStripCtrl.root.hidden = true;
  card.append(chipStripCtrl.root);

  let currentZdrOnly = false;
  attachFloatingPopoverEvents(zdrInfoBtn, () =>
    buildPopoverNodes(
      "Zero Data Retention (ZDR)",
      currentZdrOnly ? "ON" : "Optional",
      currentZdrOnly ? "" : "is-disabled",
      getZdrPolicyPopoverLines(),
    ),
  );
  attachFloatingPopoverEvents(zdrSwitch, () =>
    buildPopoverNodes(
      "Zero Data Retention (ZDR)",
      currentZdrOnly ? "ON" : "Optional",
      currentZdrOnly ? "" : "is-disabled",
      getZdrPolicyPopoverLines(),
    ),
  );

  zdrSwitch.addEventListener("click", () => {
    if (zdrSwitch.disabled) return;
    hideQuotaPopover();
    const nextZdr = !currentZdrOnly;
    if (nextZdr) {
      searchTray.resetFreeFilter();
    }
    actions.onToggleZdr(nextZdr);
  });

  const curatedCatalogIds = new Set(CURATED_OPENROUTER_MODEL_CATALOG.map((m) => m.id));

  const update = (state: AppState, writeBusy: boolean): void => {
    const snap = state.snapshot;
    const orCfg = snap?.config.providers.openrouter;
    const configured = orCfg?.api_key_configured === true;
    const savedAccounts = snap?.config.providers.openrouter_accounts ?? [];
    for (const saved of savedAccounts) {
      if (!accountDrafts.has(saved.id)) {
        accountDrafts.set(saved.id, { patch: { id: saved.id, name: saved.name, base_url: saved.base_url, enabled_models: [...saved.enabled_models], timeout_secs: saved.timeout_secs, zdr_only: saved.zdr_only }, key: "", feedback: "" });
        if (!accountCollapsed.has(saved.id)) accountCollapsed.set(saved.id, true);
        renderAccount(saved.id, saved);
      } else if (!accountCards.has(saved.id)) {
        renderAccount(saved.id, saved);
      }
    }
    for (const id of accountDrafts.keys()) if (!savedAccounts.some((saved) => saved.id === id) && !accountCards.has(id)) renderAccount(id);
    const apiKeyHint = orCfg?.api_key_hint ?? null;
    const zdrOnly = orCfg?.zdr_only === true;
    const enabledList = dedupeNormalizedModelIds(
      orCfg?.enabled_models ?? DEFAULT_ENABLED_OPENROUTER_MODELS,
      normalizeOpenRouterConfigModelId,
    );
    const enabledSet = new Set(enabledList);
    currentEnabledSet = enabledSet;

    const draft = state.openrouterApiKeyDraft ?? "";
    const keyEditOpen = state.openrouterKeyEditOpen === true;
    const clearConfirmOpen = state.openrouterClearConfirmOpen === true;
    const saving = state.openrouterSaving === true;
    const testing = state.openrouterTesting === true;
    const clearing = state.openrouterClearing === true;
    const zdrSaving = state.openrouterZdrSaving === true;
    const keyFeedback = state.openrouterKeyFeedback ?? null;
    const modelFeedback = state.openrouterModelFeedback ?? null;
    const keyStatus = state.openrouterKeyStatus ?? snap?.openrouter_key_status ?? null;
    const keyStaleError = state.openrouterKeyStaleError ?? null;
    const catalog: ReadonlyArray<OpenRouterModelInfo> | null = state.openrouterCatalog ?? null;
    const catalogLoading = state.openrouterCatalogLoading === true;
    const catalogError = state.openrouterCatalogError ?? null;
    const catalogNote = state.openrouterCatalogNote ?? null;
    const zdrFetched = state.openrouterZdrFetched === true;
    const zdrError = state.openrouterZdrError ?? null;

    const canCall = state.connected && !state.standalone;
    currentZdrOnly = zdrOnly;

    if (configured && keyStatus?.is_free_tier === true) {
      const dailyCap = keyStatus.free_model_daily_requests;
      freeTierTag.textContent =
        dailyCap !== null && Number.isFinite(dailyCap)
          ? `Free tier \u00b7 ${dailyCap}/day`
          : "Free tier";
      freeTierTag.hidden = false;
    } else {
      freeTierTag.hidden = true;
    }

    keySection.update({
      configured,
      apiKeyHint,
      keyEditOpen,
      clearConfirmOpen,
      canCall,
      writeBusy,
      saving,
      testing,
      clearing,
      draft,
      feedback: keyFeedback,
    });

    unconfiguredNoteEl.hidden = configured;

    limitsView.update(
      configured &&
        state.sidecarStatus !== "session_expired" &&
        state.sidecarStatus !== "disconnected",
      keyStatus,
      keyStaleError,
    );

    zdrSec.hidden = !configured;
    if (configured) {
      zdrSub.className = zdrOnly ? "or-zdr-sub is-active" : "or-zdr-sub";
      zdrSub.textContent = zdrOnly ? ZDR_SUBTITLE_ON : ZDR_SUBTITLE_OFF;
      zdrSwitch.setAttribute("aria-checked", String(zdrOnly));
      zdrSwitch.disabled = !canCall || writeBusy || zdrSaving;

      const coldStartOutage = zdrOnly && catalog !== null && !zdrFetched;
      zdrBanner.hidden = !coldStartOutage;
      zdrBannerRetryBtn.disabled = !canCall || catalogLoading;

      const warmStale = zdrOnly && zdrFetched && Boolean(zdrError);
      zdrStaleNote.hidden = !warmStale;
    } else {
      zdrBanner.hidden = true;
      zdrStaleNote.hidden = true;
      searchTray.close();
      chipStripCtrl.update({
        visible: false,
        items: [],
        enabledIds: enabledSet,
        canCall,
        writeBusy,
      });
      return;
    }

    catalogSyncBtn.disabled = !canCall || catalogLoading;

    const catalogSig = computeCatalogSig(catalog);
    const extraPinnedIds = enabledList.filter((id) => !curatedCatalogIds.has(id));
    const noZdrEnabledIds: string[] = [];
    const unverifiedZdrEnabledIds: string[] = [];

    const buildChipItem = (id: string, label: string, isCustom: boolean): ModelChipItem => {
      const checked = enabledSet.has(id);
      const catalogMatch = findCatalogModel(catalog, id);
      const isFreeSlug = hasColonModifier(id, "free");
      const isNonCoding = catalogMatch !== null && !catalogMatch.coding_ready;

      let isNoZdr = false;
      let isUnverifiedZdr = false;
      let isZdrStar = false;

      if (zdrFetched && zdrOnly) {
        if (catalogMatch) {
          if (!catalogMatch.zdr_supported) isNoZdr = true;
          else if (!catalogMatch.zdr_strict) isZdrStar = true;
        } else if (isCustom) {
          if (isFreeSlug) isNoZdr = true;
          else isUnverifiedZdr = true;
        }
      }

      if (checked && isNoZdr) noZdrEnabledIds.push(id);
      if (checked && isUnverifiedZdr) unverifiedZdrEnabledIds.push(id);

      const extraParts: string[] = [];
      if (isCustom) extraParts.push("is-custom");
      if (isNonCoding) extraParts.push("is-noncoding");
      if (isNoZdr || isUnverifiedZdr) extraParts.push("is-zdr-warn");

      let badge: ModelChipItem["badge"] = null;
      if (checked && isNoZdr) {
        badge = { className: "m-chip-warn", text: "\u26a0 No ZDR" };
      } else if (checked && isUnverifiedZdr) {
        badge = { className: "m-chip-warn", text: "\u26a0 ZDR unverified" };
      } else if (checked && isNonCoding) {
        badge = { className: "m-chip-warn", text: "\u26a0" };
      } else if (checked && isZdrStar) {
        badge = { className: "m-chip-zdr-star", text: "ZDR*" };
      }

      return {
        id,
        label,
        extraClass: extraParts.join(" "),
        badge,
        tooltip: {
          kind: "info",
          content: buildOpenRouterChipTooltip(id, label, catalogMatch, zdrFetched),
        },
      };
    };

    const chipItems: ModelChipItem[] = [
      ...CURATED_OPENROUTER_MODEL_CATALOG.map((c) => buildChipItem(c.id, c.label, false)),
      ...extraPinnedIds.map((id) => {
        const match = findCatalogModel(catalog, id);
        return buildChipItem(
          id,
          match ? shortLabelFromSlug(match.id) : shortLabelFromSlug(id),
          true,
        );
      }),
    ];

    const chipSig = JSON.stringify([
      chipItems.map((it) => [it.id, it.badge?.text ?? ""]),
      zdrOnly,
      zdrFetched,
      catalogSig,
    ]);

    chipStripCtrl.update({
      visible: true,
      items: chipItems,
      enabledIds: enabledSet,
      canCall,
      writeBusy,
      feedback: modelFeedback,
      structuralSig: chipSig,
    });

    const warnParts: string[] = [];
    if (noZdrEnabledIds.length > 0) {
      warnParts.push(
        `${noZdrEnabledIds.length} enabled ${noZdrEnabledIds.length === 1 ? "model has" : "models have"} no ZDR (${noZdrEnabledIds.join(", ")})`,
      );
    }
    if (unverifiedZdrEnabledIds.length > 0) {
      warnParts.push(
        `${unverifiedZdrEnabledIds.length} unverified for ZDR (${unverifiedZdrEnabledIds.join(", ")})`,
      );
    }
    if (zdrOnly && zdrFetched && warnParts.length > 0) {
      zdrChipWarnEl.textContent = `${warnParts.join(" \u00b7 ")} \u2014 outbound requests return HTTP 404 while ZDR is on.`;
      zdrChipWarnEl.hidden = false;
    } else {
      zdrChipWarnEl.hidden = true;
    }

    if (catalogError && !searchTray.isOpen()) {
      catalogNoteEl.className = "status-line warn";
      catalogNoteEl.textContent = catalogError;
      catalogNoteEl.hidden = false;
    } else if (catalogNote) {
      catalogNoteEl.className = "status-line";
      catalogNoteEl.textContent = catalogNote;
      catalogNoteEl.hidden = false;
    } else {
      catalogNoteEl.hidden = true;
    }

    searchTray.update({
      canCall,
      writeBusy,
      zdrOnly,
      zdrFetched,
      zdrError,
      catalog,
      catalogLoading,
      catalogError,
      totalCount: state.openrouterCatalogTotalCount ?? 0,
      codingReadyCount: state.openrouterCatalogCodingReadyCount ?? 0,
      enabledIds: enabledSet,
      enabledList,
      catalogSig,
    });
  };

  return {
    root: card,
    update,
    clearKeyInputDom: () => keySection.clearKeyInputDom(),
    focusKeyInput: () => keySection.focusKeyInput(),
    closeTray: () => searchTray.close(),
    destroy: () => {
      limitsView.destroy();
      searchTray.destroy();
      chipStripCtrl.destroy();
      hideQuotaPopoverIfInside(card);
      tooltip.hideIfInside(card);
    },
  };
}

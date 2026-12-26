import { createIcon, el } from "./dom.ts";
import type {
  AppState,
  CustomProviderDialect,
  CustomProviderPatch,
  InlineFeedback,
  RedactedCustomProviderConfig,
} from "./types.ts";

export interface CustomProvidersActions {
  onSaveCustomProviders: (custom: CustomProviderPatch[]) => Promise<boolean>;
  onTestCustomProvider: (id: string) => Promise<{ ok: boolean; message: string }>;
}

export interface CustomProvidersSectionController {
  root: HTMLElement;
  addDraftCard: () => void;
  hasCards: () => boolean;
  update: (state: AppState, writeBusy: boolean) => void;
}

interface CustomCardLocalState {
  key: string;
  isNew: boolean;
  id: string;
  idManuallyEdited: boolean;
  name: string;
  dialect: CustomProviderDialect;
  baseUrl: string;
  apiKeyDraft: string;
  clearKeyPending: boolean;
  keyVisible: boolean;
  enabledModels: string[];
  timeoutSecs: number;
  feedback: InlineFeedback | null;
  busy: boolean;
  testing: boolean;
}

export function slugifyCustomProviderId(name: string): string {
  const slug = name
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 32)
    .replace(/-+$/, "");
  return slug || "custom-provider";
}

function toPatch(
  item: RedactedCustomProviderConfig,
): CustomProviderPatch {
  return {
    id: item.id,
    name: item.name,
    dialect: item.dialect,
    base_url: item.base_url,
    enabled_models: [...item.enabled_models],
    timeout_secs: item.timeout_secs,
  };
}

export function createCustomProvidersSection(
  actions: CustomProvidersActions,
): CustomProvidersSectionController {
  const root = el("div", "custom-providers-list");
  root.hidden = true;

  const localStates = new Map<string, CustomCardLocalState>();
  const draftOrder: string[] = [];
  let draftCounter = 0;
  let lastState: AppState | null = null;
  let lastWriteBusy = false;

  const getConfigured = (state: AppState | null): RedactedCustomProviderConfig[] =>
    state?.snapshot?.config.providers.custom ?? [];

  const syncFromSnapshot = (state: AppState): void => {
    const configured = getConfigured(state);
    const seenIds = new Set<string>();
    for (const cfg of configured) {
      seenIds.add(cfg.id);
      const existing = localStates.get(cfg.id);
      if (!existing) {
        localStates.set(cfg.id, {
          key: cfg.id,
          isNew: false,
          id: cfg.id,
          idManuallyEdited: true,
          name: cfg.name,
          dialect: cfg.dialect,
          baseUrl: cfg.base_url,
          apiKeyDraft: "",
          clearKeyPending: false,
          keyVisible: false,
          enabledModels: [...cfg.enabled_models],
          timeoutSecs: cfg.timeout_secs,
          feedback: null,
          busy: false,
          testing: false,
        });
      } else if (!existing.busy) {
        existing.name = cfg.name;
        existing.dialect = cfg.dialect;
        existing.baseUrl = cfg.base_url;
        existing.enabledModels = [...cfg.enabled_models];
        existing.timeoutSecs = cfg.timeout_secs;
      }
    }
    for (const [key, entry] of localStates.entries()) {
      if (!entry.isNew && !seenIds.has(key)) {
        localStates.delete(key);
      }
    }
  };

  const buildPayloadList = (
    overrideKey: string | null,
    overridePatch: CustomProviderPatch | null,
    removeId: string | null,
  ): CustomProviderPatch[] => {
    const configured = getConfigured(lastState);
    const list: CustomProviderPatch[] = [];
    for (const cfg of configured) {
      if (removeId && cfg.id === removeId) continue;
      if (overrideKey === cfg.id && overridePatch) {
        list.push(overridePatch);
      } else {
        list.push(toPatch(cfg));
      }
    }
    if (overridePatch && (!overrideKey || !configured.some((c) => c.id === overrideKey))) {
      list.push(overridePatch);
    }
    return list;
  };

  const renderCard = (
    local: CustomCardLocalState,
    configuredCfg: RedactedCustomProviderConfig | null,
    canCall: boolean,
    writeBusy: boolean,
  ): HTMLElement => {
    const card = el("section", "card prov-card custom-prov-card");
    card.setAttribute("data-custom-provider", local.id || local.key);

    const hdr = el("div", "prov-hdr");
    const provId = el("div", "prov-id");
    provId.append(
      el("h3", "prov-title", local.name.trim() || "Custom provider"),
      el("span", "tag", local.isNew ? "Draft" : configuredCfg?.api_key_configured ? "Configured" : "Ready"),
    );

    const actionsRow = el("div", "prov-actions");
    if (!local.isNew) {
      const testBtn = el("button", "btn btn-sm", local.testing ? "Testing\u2026" : "Test connection");
      testBtn.type = "button";
      testBtn.disabled = !canCall || writeBusy || local.busy || local.testing;
      testBtn.addEventListener("click", () => {
        local.testing = true;
        local.feedback = null;
        render();
        void actions.onTestCustomProvider(local.id).then((res) => {
          local.testing = false;
          local.feedback = { tone: res.ok ? "ok" : "err", text: res.message };
          render();
        });
      });
      actionsRow.append(testBtn);
    }

    const removeBtn = el(
      "button",
      "btn btn-sm btn-ghost prov-cancel-add-btn",
      local.isNew ? "Cancel" : "Remove",
    );
    removeBtn.type = "button";
    removeBtn.disabled = local.isNew ? false : !canCall || writeBusy || local.busy;
    removeBtn.addEventListener("click", () => {
      if (local.isNew) {
        localStates.delete(local.key);
        const idx = draftOrder.indexOf(local.key);
        if (idx >= 0) draftOrder.splice(idx, 1);
        render();
        return;
      }
      local.busy = true;
      local.feedback = null;
      render();
      const nextList = buildPayloadList(null, null, local.id);
      void actions.onSaveCustomProviders(nextList).then((ok) => {
        local.busy = false;
        if (!ok) {
          local.feedback = { tone: "err", text: "Failed to remove custom provider" };
        }
        render();
      });
    });
    actionsRow.append(removeBtn);
    hdr.append(provId, actionsRow);
    card.append(hdr);

    const grid = el("div", "custom-prov-grid");

    // Display Name
    const nameField = el("label", "custom-prov-field");
    nameField.append(el("span", "custom-prov-lbl", "Display name"));
    const nameInp = el("input", "inp") as HTMLInputElement;
    nameInp.type = "text";
    nameInp.placeholder = "My Gateway";
    nameInp.value = local.name;
    nameInp.disabled = local.busy || writeBusy;
    nameField.append(nameInp);

    // ID (auto-slugged)
    const idField = el("label", "custom-prov-field");
    idField.append(el("span", "custom-prov-lbl", "Provider ID"));
    const idInp = el("input", "inp mono") as HTMLInputElement;
    idInp.type = "text";
    idInp.placeholder = "my-gateway";
    idInp.value = local.id;
    idInp.disabled = !local.isNew || local.busy || writeBusy;
    idInp.addEventListener("input", () => {
      local.idManuallyEdited = true;
      local.id = slugifyCustomProviderId(idInp.value);
    });
    nameInp.addEventListener("input", () => {
      local.name = nameInp.value;
      if (local.isNew && !local.idManuallyEdited) {
        local.id = slugifyCustomProviderId(local.name);
        idInp.value = local.id;
      }
    });
    idField.append(idInp);

    // Dialect
    const dialectField = el("label", "custom-prov-field");
    dialectField.append(el("span", "custom-prov-lbl", "Dialect"));
    const dialectSel = el("select", "inp") as HTMLSelectElement;
    const optOpenai = el("option", null, "OpenAI-compatible") as HTMLOptionElement;
    optOpenai.value = "openai";
    const optAnthropic = el("option", null, "Anthropic-compatible") as HTMLOptionElement;
    optAnthropic.value = "anthropic";
    dialectSel.append(optOpenai, optAnthropic);
    dialectSel.value = local.dialect;
    dialectSel.disabled = local.busy || writeBusy;
    dialectSel.addEventListener("change", () => {
      local.dialect = dialectSel.value === "anthropic" ? "anthropic" : "openai";
    });
    dialectField.append(dialectSel);

    // Base URL
    const urlField = el("label", "custom-prov-field custom-prov-field-wide");
    urlField.append(el("span", "custom-prov-lbl", "Base URL"));
    const urlInp = el("input", "inp mono") as HTMLInputElement;
    urlInp.type = "url";
    urlInp.placeholder =
      local.dialect === "anthropic" ? "https://api.anthropic.com/v1" : "https://api.openai.com/v1";
    urlInp.value = local.baseUrl;
    urlInp.disabled = local.busy || writeBusy;
    urlInp.addEventListener("input", () => {
      local.baseUrl = urlInp.value;
    });
    urlField.append(urlInp);

    grid.append(nameField, idField, dialectField, urlField);
    card.append(grid);

    // API Key row (Show/Hide + Clear)
    const keyWrap = el("div", "custom-prov-key-wrap");
    const keyLblText = configuredCfg?.api_key_configured
      ? `API Key (${configuredCfg.api_key_hint ?? "configured"})`
      : "API Key (optional)";
    keyWrap.append(el("span", "custom-prov-lbl", keyLblText));
    const keyRow = el("div", "key-row");
    const keyInp = el("input", "inp mono") as HTMLInputElement;
    keyInp.type = local.keyVisible ? "text" : "password";
    keyInp.autocomplete = "off";
    keyInp.spellcheck = false;
    keyInp.placeholder = configuredCfg?.api_key_configured
      ? "Paste new key to replace"
      : "Paste API key";
    keyInp.value = local.apiKeyDraft;
    keyInp.disabled = local.busy || writeBusy;
    keyInp.addEventListener("input", () => {
      local.apiKeyDraft = keyInp.value;
      if (local.apiKeyDraft.trim().length > 0) {
        local.clearKeyPending = false;
      }
    });

    const toggleVisBtn = el("button", "btn btn-sm", local.keyVisible ? "Hide" : "Show");
    toggleVisBtn.type = "button";
    toggleVisBtn.addEventListener("click", () => {
      local.keyVisible = !local.keyVisible;
      keyInp.type = local.keyVisible ? "text" : "password";
      toggleVisBtn.textContent = local.keyVisible ? "Hide" : "Show";
    });

    keyRow.append(keyInp, toggleVisBtn);
    if (configuredCfg?.api_key_configured || local.apiKeyDraft.length > 0) {
      const clearKeyBtn = el(
        "button",
        "btn btn-sm",
        local.clearKeyPending ? "Will clear on Save" : "Clear",
      );
      clearKeyBtn.type = "button";
      clearKeyBtn.disabled = local.busy || writeBusy;
      clearKeyBtn.addEventListener("click", () => {
        local.apiKeyDraft = "";
        keyInp.value = "";
        if (configuredCfg?.api_key_configured) {
          local.clearKeyPending = !local.clearKeyPending;
        } else {
          local.clearKeyPending = false;
        }
        render();
      });
      keyRow.append(clearKeyBtn);
    }
    keyWrap.append(keyRow);
    card.append(keyWrap);

    // Custom Model IDs
    const modSec = el("div", "divider");
    const mh = el("div", "sec-h");
    mh.append(
      el("h4", "sec-t", "Enabled models"),
      el("span", "sec-right sec-count num", `${local.enabledModels.length} enabled`),
    );
    modSec.append(mh);

    const chipStrip = el("div", "chip-strip");
    for (const modelId of local.enabledModels) {
      const chip = el("button", "m-chip is-custom");
      chip.type = "button";
      chip.dataset.modelId = modelId;
      chip.setAttribute("role", "checkbox");
      chip.setAttribute("aria-checked", "true");
      chip.disabled = local.busy || writeBusy;
      const chk = el("span", "chk");
      chk.append(createIcon("check"));
      chip.append(chk, el("span", null, modelId));
      chip.addEventListener("click", () => {
        local.enabledModels = local.enabledModels.filter((m) => m !== modelId);
        render();
      });
      chipStrip.append(chip);
    }
    modSec.append(chipStrip);

    const adderRow = el("div", "custom-model-adder");
    const modelInp = el("input", "inp custom-model-input") as HTMLInputElement;
    modelInp.type = "text";
    modelInp.placeholder = "Add model ID (e.g. llama-3.3-70b)";
    modelInp.setAttribute("aria-label", "Add custom provider model ID");
    modelInp.disabled = local.busy || writeBusy;
    const addModelBtn = el("button", "btn btn-sm custom-model-add-btn", "+ Add");
    addModelBtn.type = "button";
    addModelBtn.disabled = local.busy || writeBusy;
    const addModel = (): void => {
      const trimmed = modelInp.value.trim();
      if (!trimmed) return;
      if (!local.enabledModels.includes(trimmed)) {
        local.enabledModels = [...local.enabledModels, trimmed];
      }
      modelInp.value = "";
      render();
    };
    addModelBtn.addEventListener("click", addModel);
    modelInp.addEventListener("keydown", (e: KeyboardEvent) => {
      if (e.key === "Enter") {
        e.preventDefault();
        addModel();
      }
    });
    adderRow.append(modelInp, addModelBtn);
    modSec.append(adderRow);
    card.append(modSec);

    // Save bar + feedback
    const foot = el("div", "custom-prov-foot");
    const saveBtn = el("button", "btn btn-primary btn-sm", local.busy ? "Saving\u2026" : "Save");
    saveBtn.type = "button";
    saveBtn.disabled = !canCall || writeBusy || local.busy;
    saveBtn.addEventListener("click", () => {
      const trimmedName = local.name.trim();
      const trimmedId = slugifyCustomProviderId(local.id || trimmedName);
      const trimmedUrl = local.baseUrl.trim();
      if (!trimmedName || !trimmedUrl) {
        local.feedback = { tone: "err", text: "Display name and Base URL are required" };
        render();
        return;
      }
      const patch: CustomProviderPatch = {
        id: trimmedId,
        name: trimmedName,
        dialect: local.dialect,
        base_url: trimmedUrl,
        enabled_models: [...local.enabledModels],
        timeout_secs: local.timeoutSecs,
      };
      const trimmedKey = local.apiKeyDraft.trim();
      if (trimmedKey.length > 0) {
        patch.api_key = { set: trimmedKey };
      } else if (local.clearKeyPending) {
        patch.api_key = "clear";
      }

      local.busy = true;
      local.feedback = null;
      render();
      const nextList = buildPayloadList(local.isNew ? null : local.id, patch, null);
      void actions.onSaveCustomProviders(nextList).then((ok) => {
        local.busy = false;
        if (ok) {
          local.apiKeyDraft = "";
          local.clearKeyPending = false;
          if (local.isNew) {
            localStates.delete(local.key);
            const idx = draftOrder.indexOf(local.key);
            if (idx >= 0) draftOrder.splice(idx, 1);
          } else {
            local.feedback = { tone: "ok", text: "Saved" };
          }
        } else {
          local.feedback = { tone: "err", text: "Save failed" };
        }
        render();
      });
    });

    foot.append(saveBtn);
    if (local.feedback) {
      const status = el("span", `status-line ${local.feedback.tone}`, local.feedback.text);
      status.setAttribute("role", "status");
      foot.append(status);
    }
    card.append(foot);
    return card;
  };

  const render = (): void => {
    const state = lastState;
    const canCall = state ? state.connected && !state.standalone : false;
    const writeBusy = lastWriteBusy;
    const configured = getConfigured(state);
    const nodes: HTMLElement[] = [];

    for (const cfg of configured) {
      const local = localStates.get(cfg.id);
      if (local) {
        nodes.push(renderCard(local, cfg, canCall, writeBusy));
      }
    }
    for (const draftKey of draftOrder) {
      const local = localStates.get(draftKey);
      if (local) {
        nodes.push(renderCard(local, null, canCall, writeBusy));
      }
    }

    root.hidden = nodes.length === 0;
    root.replaceChildren(...nodes);
  };

  return {
    root,
    addDraftCard: () => {
      draftCounter += 1;
      const key = `__draft_${draftCounter}`;
      draftOrder.push(key);
      localStates.set(key, {
        key,
        isNew: true,
        id: "",
        idManuallyEdited: false,
        name: "",
        dialect: "openai",
        baseUrl: "",
        apiKeyDraft: "",
        clearKeyPending: false,
        keyVisible: false,
        enabledModels: [],
        timeoutSecs: 120,
        feedback: null,
        busy: false,
        testing: false,
      });
      render();
    },
    hasCards: () => getConfigured(lastState).length > 0 || draftOrder.length > 0,
    update: (state: AppState, writeBusy: boolean) => {
      lastState = state;
      lastWriteBusy = writeBusy;
      syncFromSnapshot(state);
      render();
    },
  };
}

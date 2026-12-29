import { el } from "./dom.ts";
import type { AppState, ApiKeyPatch, ModelTestResult, RedactedProviderAccountConfig, TestConnectionArgs } from "./types.ts";

export type AccountProvider = "magpie" | "tokens_bd";
export interface ProviderAccountPatch {
  id: string;
  name: string;
  base_url: string;
  enabled_models: string[];
  timeout_secs: number;
  api_key?: ApiKeyPatch;
}
export interface ProviderAccountsActions {
  onSaveAccounts: (provider: AccountProvider, accounts: ProviderAccountPatch[]) => Promise<boolean>;
  onTestConnection: (args: TestConnectionArgs) => Promise<{ ok: boolean; message: string }>;
  onTestModel: (provider: AccountProvider, accountId: string, model: string) => Promise<ModelTestResult>;
  onFetchModels: (args: { dialect: "openai"; base_url: string; api_key?: string | null }) => Promise<{ ok: boolean; models: string[]; message?: string }>;
}

export function createProviderAccountsSection(actions: ProviderAccountsActions) {
  const root = el("div", "provider-accounts-list");
  const cards = new Map<string, HTMLElement>();
  const drafts = new Map<string, { provider: AccountProvider; account: ProviderAccountPatch }>();
  const keyDrafts = new Map<string, string>();
  const feedback = new Map<string, string>();
  const connectionResults = new Map<string, boolean>();
  const collapsed = new Map<string, boolean>();
  const savedAccounts = new Map<AccountProvider, RedactedProviderAccountConfig[]>();
  const unsavedKeys = new Set<string>();
  const labels: Record<AccountProvider, string> = { magpie: "Magpie", tokens_bd: "tokens.bd" };
  const defaults: Record<AccountProvider, string> = { magpie: "http://127.0.0.1:3425/v1", tokens_bd: "https://api.tokens.bd/v1" };

  const add = (provider: AccountProvider): void => {
    const id = `${provider}-account-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
    const key = `${provider}:${id}`;
    unsavedKeys.add(key);
    drafts.set(key, { provider, account: { id, name: labels[provider], base_url: defaults[provider], enabled_models: [], timeout_secs: 120 } });
    keyDrafts.set(key, "");
    collapsed.set(key, false);
    render(key);
  };

  const render = (keyId: string): void => {
    cards.get(keyId)?.remove();
    const entry = drafts.get(keyId);
    if (!entry) return;
    const { provider, account: item } = entry;
    const saved = (savedAccounts.get(provider) ?? []).find((account) => account.id === item.id);
    const connected = connectionResults.get(keyId) ?? false;
    const isCollapsed = collapsed.get(keyId) === true;
    const card = el("section", `prov-card provider-account-card${connected ? " is-connected" : ""}${isCollapsed ? " is-collapsed" : ""}`);
    card.setAttribute("data-account-provider", provider);
    card.setAttribute("data-account-id", item.id);

    const header = el("div", "prov-hdr");
    const title = el("h3", "prov-title", item.name || `${labels[provider]} account`);
    const health = el("span", connected ? "tag tag-ok" : "tag", connected ? "Connected" : saved?.api_key_configured ? "Configured" : "Not tested");
    const count = el("span", "muted", `${item.enabled_models.length} enabled ${item.enabled_models.length === 1 ? "model" : "models"}`);
    const toggle = el("button", "btn btn-sm btn-ghost", isCollapsed ? "Expand" : "Collapse");
    toggle.type = "button";
    toggle.setAttribute("aria-expanded", String(!isCollapsed));
    toggle.setAttribute("data-account-toggle", "");
    toggle.addEventListener("click", () => {
      collapsed.set(keyId, !isCollapsed);
      render(keyId);
      cards.get(keyId)?.querySelector<HTMLButtonElement>("[data-account-toggle]")?.focus();
    });
    header.append(title, health, count, toggle);
    card.append(header);

    const body = el("div", "prov-account-body");
    body.hidden = isCollapsed;

    const name = el("input", "text-input") as HTMLInputElement;
    name.value = item.name; name.setAttribute("aria-label", `${labels[provider]} account name`);
    const url = el("input", "text-input") as HTMLInputElement;
    url.type = "url"; url.value = item.base_url; url.setAttribute("aria-label", `${labels[provider]} base URL`);
    const apiKey = el("input", "text-input") as HTMLInputElement;
    apiKey.type = "password"; apiKey.value = keyDrafts.get(keyId) ?? ""; apiKey.setAttribute("aria-label", `${labels[provider]} API key`);
    apiKey.placeholder = saved?.api_key_configured ? "Paste new key to replace" : "Paste API key";
    const models = el("input", "text-input") as HTMLInputElement;
    models.value = item.enabled_models.join(", "); models.setAttribute("aria-label", `${labels[provider]} enabled models`);
    models.placeholder = "Comma-separated model IDs";
    const testModel = el("input", "text-input") as HTMLInputElement;
    testModel.placeholder = "Model ID to test"; testModel.setAttribute("aria-label", `${labels[provider]} model to test`);
    const status = el("p", "status-line", feedback.get(keyId) ?? "");
    const syncDraftFromInputs = (): void => {
      item.name = name.value;
      item.base_url = url.value;
      keyDrafts.set(keyId, apiKey.value);
      item.enabled_models = models.value.split(",").map((m) => m.trim()).filter(Boolean);
      title.textContent = item.name.trim() || `${labels[provider]} account`;
      count.textContent = `${item.enabled_models.length} enabled ${item.enabled_models.length === 1 ? "model" : "models"}`;
    };
    for (const input of [name, url, apiKey, models]) input.addEventListener("input", () => {
      syncDraftFromInputs();
      if (!connectionResults.get(keyId)) return;
      connectionResults.set(keyId, false);
      card.classList.remove("is-connected");
      health.className = "tag";
      health.textContent = saved?.api_key_configured ? "Configured" : "Not tested";
    });
    body.append(name, url, apiKey, models);

    const fetchModels = el("button", "btn btn-secondary", "Fetch models");
    fetchModels.type = "button"; fetchModels.setAttribute("data-action", "fetch-account-models");
    fetchModels.addEventListener("click", async () => {
      const baseUrl = url.value.trim();
      if (!baseUrl) {
        feedback.set(keyId, "Enter a base URL first");
        status.textContent = "Enter a base URL first";
        return;
      }
      fetchModels.disabled = true; status.textContent = "Fetching models…";
      const secret = apiKey.value.trim();
      try {
        const result = await actions.onFetchModels({ dialect: "openai", base_url: baseUrl, ...(secret ? { api_key: secret } : {}) });
        if (result.ok) {
          const existing = new Set(models.value.split(",").map((model) => model.trim()).filter(Boolean));
          for (const model of result.models) existing.add(model);
          models.value = [...existing].join(", ");
          syncDraftFromInputs();
          const msg = `Found ${result.models.length} model${result.models.length === 1 ? "" : "s"}`;
          feedback.set(keyId, msg);
          status.textContent = msg;
        } else {
          const msg = result.message ?? "Model discovery failed";
          feedback.set(keyId, msg);
          status.textContent = msg;
        }
      } catch (error) {
        const msg = error instanceof Error ? error.message : "Model discovery failed";
        feedback.set(keyId, msg);
        status.textContent = msg;
      } finally { fetchModels.disabled = false; }
    });
    body.append(fetchModels);

    const testConnection = el("button", "btn btn-secondary", "Test connection");
    testConnection.type = "button";
    testConnection.addEventListener("click", async () => {
      syncDraftFromInputs();
      testConnection.disabled = true;
      feedback.set(keyId, "Testing connection…");
      status.textContent = "Testing connection…";
      try {
        const secret = apiKey.value.trim();
        const result = await actions.onTestConnection({ provider, account_id: item.id, base_url: url.value.trim(), ...(secret ? { api_key: secret } : {}) });
        connectionResults.set(keyId, result.ok);
        feedback.set(keyId, result.message);
        render(keyId);
      } catch (error) {
        connectionResults.set(keyId, false);
        feedback.set(keyId, error instanceof Error ? error.message : "Connection test failed");
        render(keyId);
      } finally { testConnection.disabled = false; }
    });
    body.append(testConnection);

    const creditNote = el("p", "test-credit-note", "Running a model test sends an inference request and may consume provider credits.");
    const test = el("button", "btn btn-secondary", "Test model");
    test.type = "button";
    test.addEventListener("click", async () => {
      const model = testModel.value.trim();
      if (!model) { status.textContent = "Enter a model ID to test"; return; }
      if (!saved) { status.textContent = "Save this account before testing a model"; return; }
      if (name.value.trim() !== saved.name || url.value.trim() !== saved.base_url || JSON.stringify(models.value.split(",").map((value) => value.trim()).filter(Boolean)) !== JSON.stringify(saved.enabled_models) || Boolean(apiKey.value.trim())) {
        status.textContent = "Save account changes before testing this model"; return;
      }
      test.disabled = true; status.textContent = "Testing model…";
      try {
        const result = await actions.onTestModel(provider, item.id, model);
        const msg = `${result.message}${result.latency_ms === null ? "" : ` · ${result.latency_ms} ms`}`;
        feedback.set(keyId, msg);
        status.textContent = msg;
      } catch (error) {
        const msg = error instanceof Error ? error.message : "Model test failed";
        feedback.set(keyId, msg);
        status.textContent = msg;
      } finally { test.disabled = false; }
    });
    body.append(testModel, creditNote, test, status);

    const save = el("button", "btn btn-primary", "Save account"); save.type = "button";
    save.addEventListener("click", async () => {
      const patch: ProviderAccountPatch = { ...item, name: name.value.trim(), base_url: url.value.trim(), enabled_models: [...new Set(models.value.split(",").map((m) => m.trim()).filter(Boolean))] };
      if (!/^[a-z0-9-]+$/.test(patch.id) || !patch.name || !patch.base_url) { status.textContent = "Use a lowercase account ID with letters, numbers, or hyphens; name and base URL are required"; return; }
      if (apiKey.value.trim()) patch.api_key = { set: apiKey.value.trim() };
      const keep = (savedAccounts.get(provider) ?? []).filter((account) => account.id !== patch.id).map((account) => ({ id: account.id, name: account.name, base_url: account.base_url, enabled_models: [...account.enabled_models], timeout_secs: account.timeout_secs }));
      save.disabled = true;
      try {
        const ok = await actions.onSaveAccounts(provider, [...keep, patch]);
        if (ok) {
          // Note: drafts/keys/cards cleanup is handled by update()
          unsavedKeys.delete(keyId);
        } else status.textContent = "Account could not be saved";
      } finally { save.disabled = false; }
    });
    body.append(save);

    const remove = el("button", "btn btn-ghost", saved ? "Remove" : "Cancel"); remove.type = "button";
    remove.addEventListener("click", async () => {
      if (!saved) { unsavedKeys.delete(keyId); drafts.delete(keyId); keyDrafts.delete(keyId); feedback.delete(keyId); collapsed.delete(keyId); cards.delete(keyId); card.remove(); return; }
      if (remove.getAttribute("data-confirm") !== "yes") {
        remove.setAttribute("data-confirm", "yes"); remove.textContent = "Confirm remove"; status.textContent = `Remove ${saved.name}?`; return;
      }
      const keep = (savedAccounts.get(provider) ?? []).filter((account) => account.id !== item.id).map((account) => ({ id: account.id, name: account.name, base_url: account.base_url, enabled_models: [...account.enabled_models], timeout_secs: account.timeout_secs }));
      remove.disabled = true;
      try {
        if (await actions.onSaveAccounts(provider, keep)) {
          // Note: drafts/keys/cards cleanup is handled by update()
          unsavedKeys.delete(keyId);
        } else status.textContent = "Account could not be removed";
      } finally { remove.disabled = false; }
    });
    body.append(remove);
    card.append(body);
    cards.set(keyId, card); root.append(card);
  };

  return {
    root,
    add,
    update(state: AppState): void {
      const providers = state.snapshot?.config.providers;
      const liveKeys = new Set<string>();
      for (const provider of ["magpie", "tokens_bd"] as const) {
        const accounts = providers?.[provider === "magpie" ? "magpie_accounts" : "tokens_bd_accounts"] ?? [];
        savedAccounts.set(provider, accounts);
        for (const account of accounts) {
          const key = `${provider}:${account.id}`;
          liveKeys.add(key);
          unsavedKeys.delete(key);
          if (drafts.has(key)) continue;
          drafts.set(key, { provider, account: { id: account.id, name: account.name, base_url: account.base_url, enabled_models: [...account.enabled_models], timeout_secs: account.timeout_secs } });
          collapsed.set(key, true);
          render(key);
        }
      }
      for (const key of [...drafts.keys()]) {
        if (!liveKeys.has(key) && !unsavedKeys.has(key)) {
          drafts.delete(key);
          keyDrafts.delete(key);
          feedback.delete(key);
          collapsed.delete(key);
          cards.get(key)?.remove();
          cards.delete(key);
        }
      }
    },
  };
}

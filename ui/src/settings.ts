import {
  createAdvancedSettingsSection,
  type AdvancedSettingsActions,
} from "./advanced_settings.ts";
import { createAntigravityCard } from "./antigravity_quota.ts";
import {
  CURATED_OLLAMA_MODEL_CATALOG,
  DEFAULT_ENABLED_MODELS,
  DEFAULT_ENABLED_OLLAMA_MODELS,
  LIVE_PROVIDERS,
} from "./catalogs.ts";
import { createOllamaLimitsView } from "./codex_limits.ts";
import { createCodexSettingsCard } from "./codex_settings.ts";
import { createCustomProvidersSection } from "./custom_providers.ts";
import { el, type TooltipController } from "./dom.ts";
import { createOllamaLocalSettingsCard } from "./ollama_local_settings.ts";
import {
  createOpenCodeGoCard,
  type OpenCodeGoCardController,
  type OpenCodeGoCardDeps,
} from "./opencode_go.ts";
import { createOpenRouterSettingsCard } from "./openrouter_settings.ts";
import { createProviderAccountsSection } from "./provider_accounts.ts";
import type { ProviderActionSet } from "./provider_actions.ts";
import {
  createApiKeySection,
  createModelChipStrip,
  type ModelChipItem,
} from "./provider_card.ts";
import { isWriteInFlight } from "./state.ts";
import { installMagpie } from "./transport.ts";
import type { AppState } from "./types.ts";

export type SettingsViewActions = AdvancedSettingsActions;

export interface SettingsViewDeps {
  advanced: SettingsViewActions;
  providers: ProviderActionSet;
  openCodeGo: OpenCodeGoCardDeps;
  tooltip: TooltipController;
}

export interface SettingsViewController {
  root: HTMLElement;
  providerStack: HTMLElement;
  openCodeGo: OpenCodeGoCardController;
  update: (state: AppState) => void;
  clearKeyInputDom: () => void;
  focusKeyInput: () => void;
  clearCodexManualInputDom: () => void;
  clearOllamaKeyInputDom: () => void;
  focusOllamaKeyInput: () => void;
  clearOpenRouterKeyInputDom: () => void;
  focusOpenRouterKeyInput: () => void;
  closeOpenRouterTray: () => void;
  destroy: () => void;
}

const OLLAMA_KEY_PORTAL_URL = "https://ollama.com/settings/keys";
const OLLAMA_KEY_PORTAL_DISPLAY = "ollama.com/settings/keys";

type AddableProviderId = "gemini" | "codex" | "ollama" | "ollama-local" | "openrouter" | "opencode-go" | "tokens_bd";
type ProviderChoiceId = "magpie" | "openrouter" | "tokens-bd" | "custom";

const PROVIDER_CHOICES: ReadonlyArray<{ id: ProviderChoiceId; label: string }> = [
  { id: "magpie", label: "Magpie" },
  { id: "openrouter", label: "OpenRouter" },
  { id: "tokens-bd", label: "tokens.bd" },
  { id: "custom", label: "Custom" },
];

export function createSettingsView(deps: SettingsViewDeps): SettingsViewController {
  const { advanced, providers, openCodeGo, tooltip } = deps;
  const root = el("div", "settings-panel");
  const expandedProviders = new Set<AddableProviderId>();
  let lastState: AppState | null = null;

  // Section A: Model providers
  root.append(el("h2", "sec-kicker", "Model providers"));
  const providerStack = el("div", "provider-stack");

  const antigravityCard = createAntigravityCard();

  // Provider 1: Google AI Studio (Gemini)
  const geminiProvider = LIVE_PROVIDERS[0];
  const geminiKeySection = createApiKeySection({
    provider: "gemini",
    title: geminiProvider.title,
    inputId: "gemini-api-key",
    inputLabel: "Google AI Studio API key",
    unconfiguredPlaceholder: "Paste Google AI Studio API key",
    replacePlaceholder: "Paste new key to replace",
    confirmClearPrompt: "Remove stored Google AI Studio key?",
    configuredFallbackText: "Configured",
    keyPortalUrl: geminiProvider.keyPortalUrl,
    keyPortalDisplay: geminiProvider.keyPortalDisplay,
    getKeyVisibility: "when-editing",
    feedbackTarget: "split-inline-and-line",
    ...providers.gemini,
  });
  const geminiChipItems: ReadonlyArray<ModelChipItem> = geminiProvider.models.map((model) => ({
    id: model.id,
    label: model.label,
    tooltip: { kind: "model", model },
  }));
  const geminiCuratedIds = new Set(geminiProvider.models.map((m) => m.id));
  let currentGeminiEnabledSet: ReadonlySet<string> = new Set(DEFAULT_ENABLED_MODELS);
  const geminiChipStrip = createModelChipStrip({
    ariaLabel: "Enabled Google AI Studio models",
    tooltip,
    initialCountText: `${DEFAULT_ENABLED_MODELS.length} enabled`,
    feedbackPlacement: "count",
    onToggleModel: providers.gemini.onToggleModel,
    onAddCustomModel: (modelId) => {
      if (!currentGeminiEnabledSet.has(modelId)) {
        providers.gemini.onToggleModel(modelId);
      }
    },
    customModelPlaceholder: "Add custom Gemini model ID",
    onRestoreDefaultModels: providers.gemini.onRestoreDefaultModels,
  });
  geminiKeySection.root.append(geminiChipStrip.root);

  // Provider 2: OpenAI Codex (ChatGPT OAuth)
  const codexCard = createCodexSettingsCard(providers.codex, tooltip);

  // Provider 3: Ollama Cloud
  const ollamaKeySection = createApiKeySection({
    provider: "ollama",
    title: "Ollama",
    inputId: "ollama-api-key",
    inputLabel: "Ollama API key",
    unconfiguredPlaceholder: "Paste Ollama API key",
    replacePlaceholder: "Paste new key to replace",
    confirmClearPrompt: "Remove stored Ollama API key?",
    configuredFallbackText: "Configured",
    keyPortalUrl: OLLAMA_KEY_PORTAL_URL,
    keyPortalDisplay: OLLAMA_KEY_PORTAL_DISPLAY,
    getKeyVisibility: "when-editing",
    feedbackTarget: "split-inline-and-line",
    ...providers.ollama,
  });
  const ollamaChipItems: ReadonlyArray<ModelChipItem> = CURATED_OLLAMA_MODEL_CATALOG.map(
    (model) => ({
      id: model.id,
      label: model.label,
      tooltip: { kind: "model", model },
    }),
  );
  const ollamaCuratedIds = new Set(CURATED_OLLAMA_MODEL_CATALOG.map((m) => m.id));
  let currentOllamaEnabledSet: ReadonlySet<string> = new Set(DEFAULT_ENABLED_OLLAMA_MODELS);
  const ollamaChipStrip = createModelChipStrip({
    ariaLabel: "Enabled Ollama models",
    tooltip,
    initialCountText: `${DEFAULT_ENABLED_OLLAMA_MODELS.length} enabled`,
    feedbackPlacement: "count",
    onToggleModel: providers.ollama.onToggleModel,
    onAddCustomModel: (modelId) => {
      if (!currentOllamaEnabledSet.has(modelId)) {
        providers.ollama.onToggleModel(modelId);
      }
    },
    customModelPlaceholder: "Add custom Ollama model ID",
    onRestoreDefaultModels: providers.ollama.onRestoreDefaultModels,
  });
  const ollamaLimitsView = createOllamaLimitsView();
  ollamaKeySection.root.append(ollamaChipStrip.root, ollamaLimitsView.root);

  // Provider 4: OpenRouter
  const openRouterCard = createOpenRouterSettingsCard(providers.openrouter, tooltip);

  // Provider 5: OpenCode Go
  const openCodeGoCard = createOpenCodeGoCard(openCodeGo);

  // Provider 6: Ollama Local
  const ollamaLocalCard = createOllamaLocalSettingsCard(providers.ollamaLocal, tooltip);

  providerStack.append(
    antigravityCard.root,
    geminiKeySection.root,
    codexCard.root,
    ollamaKeySection.root,
    openRouterCard.root,
    openCodeGoCard.root,
    ollamaLocalCard.root,
  );

  // Provider 7+: Multiple Custom Providers
  const customProvidersSection = createCustomProvidersSection(
    providers.custom ?? {
      onSaveCustomProviders: async () => false,
      onSaveProviderAccounts: async () => false,
      onTestCustomProvider: async () => ({ ok: false, message: "Unavailable" }),
      onTestProviderConnection: async () => ({ ok: false, message: "Unavailable" }),
      onTestCustomModel: async () => ({ ok: false, latency_ms: null, message: "Unavailable" }),
    },
  );
  providerStack.append(customProvidersSection.root);
  const providerAccountsSection = createProviderAccountsSection({
    onSaveAccounts: providers.custom?.onSaveProviderAccounts ?? (async () => false),
    onTestConnection: providers.custom?.onTestProviderConnection ?? (async () => ({ ok: false, message: "Unavailable" })),
    onTestModel: async (provider, accountId, model) => {
      const result = await (providers.custom?.onTestCustomModel ?? (async () => ({ ok: false, latency_ms: null, message: "Unavailable" })))({
        provider,
        account_id: accountId,
        model,
      });
      return result;
    },
    onFetchModels: async (args) => (providers.custom?.onFetchCustomProviderModels ?? (async () => ({ ok: false, models: [], message: "Unavailable" })))(args),
  });
  providerStack.append(providerAccountsSection.root);
  const magpieInstallRow = el("div", "magpie-install-row");
  const magpieInstallButton = el("button", "btn btn-secondary", "Install Magpie (WinGet)");
  magpieInstallButton.type = "button";
  const magpieInstallStatus = el("span", "status-line");
  const magpieFallback = el("a", null, "Download Magpie from GitHub");
  magpieFallback.href = "https://github.com/yetone/Magpie/releases";
  magpieFallback.target = "_blank";
  magpieFallback.rel = "noopener noreferrer";
  magpieFallback.hidden = true;
  magpieInstallButton.addEventListener("click", async () => {
    if (magpieInstallButton.disabled) return;
    magpieInstallButton.disabled = true;
    magpieInstallButton.textContent = "Installing…";
    magpieInstallStatus.textContent = "Starting WinGet installation…";
    if (lastState) { lastState.magpieInstalling = true; update(lastState); }
    try {
      const result = await installMagpie();
      magpieInstallStatus.textContent = result.message;
      magpieFallback.hidden = result.installed;
      if (lastState) lastState.magpieInstallResult = result;
    } catch (error) {
      magpieInstallStatus.textContent = error instanceof Error ? error.message : "Magpie installation failed";
      magpieFallback.hidden = false;
    } finally {
      magpieInstallButton.disabled = false;
      magpieInstallButton.textContent = "Install Magpie (WinGet)";
      if (lastState) { lastState.magpieInstalling = false; update(lastState); }
    }
  });
  magpieInstallRow.append(magpieInstallButton, magpieInstallStatus, magpieFallback);
  providerStack.append(magpieInstallRow);

  const cancelAddBtns = new Map<AddableProviderId, HTMLButtonElement>();
  const attachCancelAddButton = (id: AddableProviderId, cardRoot: HTMLElement): void => {
    const btn = el("button", "btn btn-sm btn-ghost prov-cancel-add-btn", "Cancel");
    btn.type = "button";
    btn.hidden = true;
    btn.setAttribute("data-cancel-add-provider", id);
    btn.addEventListener("click", () => {
      expandedProviders.delete(id);
      if (lastState) {
        if (id === "gemini") {
          lastState.apiKeyDraft = "";
          lastState.keyFeedback = null;
          lastState.geminiKeyEditOpen = false;
          geminiKeySection.clearKeyInputDom();
        } else if (id === "ollama") {
          lastState.ollamaApiKeyDraft = "";
          lastState.ollamaKeyFeedback = null;
          lastState.ollamaKeyEditOpen = false;
          ollamaKeySection.clearKeyInputDom();
        } else if (id === "openrouter") {
          lastState.openrouterApiKeyDraft = "";
          lastState.openrouterKeyFeedback = null;
          lastState.openrouterKeyEditOpen = false;
          openRouterCard.clearKeyInputDom();
        } else if (id === "codex") {
          lastState.codexFeedback = null;
          lastState.codexManualFallbackOpen = false;
        } else if (id === "ollama-local") {
          lastState.ollamaLocalFeedback = null;
        }
        update(lastState);
      }
    });
    const host =
      cardRoot.querySelector(".prov-actions") ??
      cardRoot.querySelector(".prov-hdr") ??
      cardRoot;
    host.append(btn);
    cancelAddBtns.set(id, btn);
  };

  attachCancelAddButton("gemini", geminiKeySection.root);
  attachCancelAddButton("codex", codexCard.root);
  attachCancelAddButton("ollama", ollamaKeySection.root);
  attachCancelAddButton("openrouter", openRouterCard.root);
  attachCancelAddButton("opencode-go", openCodeGoCard.root);
  attachCancelAddButton("ollama-local", ollamaLocalCard.root);

  root.append(providerStack);

  // Expressive Day-0 "+ Add provider" picker for unconfigured providers
  const addProviderWrap = el("div", "add-provider-sec");
  addProviderWrap.append(el("div", "add-provider-hdr", "Add provider"));
  const addProviderPills = el("div", "add-provider-pills");
  const addProviderBtns = new Map<ProviderChoiceId, HTMLButtonElement>();
  for (const item of PROVIDER_CHOICES) {
    const btn = el("button", "add-provider-pill", `+ ${item.label}`);
    btn.type = "button";
    btn.setAttribute("data-add-provider", item.id);
    if (item.id === "openrouter") {
      btn.addEventListener("click", () => {
        expandedProviders.add("openrouter");
        if (lastState) {
          update(lastState);
        }
        openRouterCard.focusKeyInput();
      });
    } else if (item.id === "custom") {
      btn.addEventListener("click", () => customProvidersSection.addDraftCard());
    } else if (item.id === "tokens-bd") {
      btn.addEventListener("click", () => providerAccountsSection.add("tokens_bd"));
    } else {
      btn.addEventListener("click", () => providerAccountsSection.add("magpie"));
      btn.hidden = false;
    }
    addProviderBtns.set(item.id, btn);
    addProviderPills.append(btn);
  }
  addProviderWrap.append(addProviderPills);
  root.append(addProviderWrap);
  // Section B: Collapsed Advanced Disclosure
  const advSection = createAdvancedSettingsSection(advanced);
  root.append(advSection.root);

  // Provider card collapsing: keep only first 3 cards compact with green connected styling
  const PROVIDER_ORDER = ['magpie', 'openrouter', 'tokens_bd', 'custom'];
  const MAX_VISIBLE_CARDS = 3;

  const collapseProviderCards = (currentCards) => {
    if (currentCards.length <= MAX_VISIBLE_CARDS) {
      // No collapsing needed, just make them compact
      currentCards.forEach(card => {
        card.setCompactState(true);
        card.showCompactInfo();
      });
      return currentCards;
    }

    // Keep only the first MAX_VISIBLE_CARDS cards
    const keptCards = currentCards.slice(0, MAX_VISIBLE_CARDS);
    const removedCards = currentCards.slice(MAX_VISIBLE_CARDS);

    // Remove later configured cards from DOM
    removedCards.forEach(card => {
      if (card.element && card.element.parentNode) {
        card.element.parentNode.removeChild(card.element);
      }
    });

    // Make kept cards compact with green status styling
    keptCards.forEach(card => {
      card.setCompactState(true);
      card.showCompactInfo();
      card.updateStatusStyle('connected');
    });

    return keptCards;
  };

  // Initialize on settings page load
  const initializeProviderCollapse = () => {
    const providerCards = document.querySelectorAll('.provider-card:not(.custom-prov-card)');
    const cardsArray = Array.from(providerCards);

    // Filter to only visible providers in order
    const visibleCards = cardsArray.filter(card => {
      const providerName = card.dataset.provider || '';
      return PROVIDER_ORDER.includes(providerName);
    });

    collapseProviderCards(visibleCards);
  };

  initializeProviderCollapse();

  // Add provider section cleanup
  const PROVIDER_CHOICES_FIXED = ['magpie', 'openrouter', 'tokens_bd', 'custom'];
  const AVAILABLE_PROVIDERS = ['magpie', 'openrouter', 'tokens_bd', 'custom'];

  const addProviderSectionCleanup = () => {
    // Hide all provider options except the allowed ones
    const providerOptions = document.querySelectorAll('.add-provider-pill');
    
    providerOptions.forEach(option => {
      const providerName = option.dataset.addProvider || '';
      
      if (!AVAILABLE_PROVIDERS.includes(providerName)) {
        // Hide unavailable providers
        option.style.display = 'none';
      }
    });

    // Set up the add provider form with only available providers
    const addProviderForm = document.querySelector('.add-provider-form');
    if (addProviderForm) {
      // Remove old provider fields that are no longer shown
      const oldProviders = addProviderForm.querySelectorAll('.provider-field:not(.magpie, .openrouter, .tokens_bd, .custom)');
      oldProviders.forEach(field => field.remove());
    }

    // Initialize provider selection with only available providers
    const providerSelect = document.querySelector('.provider-select');
    if (providerSelect) {
      // Clear and add only available providers
      providerSelect.innerHTML = '';
      
      PROVIDER_CHOICES_FIXED.forEach(provider => {
        const option = document.createElement('option');
        option.value = provider;
        option.textContent = provider.charAt(0).toUpperCase() + provider.slice(1);
        providerSelect.appendChild(option);
      });
    }

    // Handle adding new provider accounts
    const addAccountBtn = document.querySelector('.add-account-btn');
    if (addAccountBtn) {
      addAccountBtn.addEventListener('click', () => {
        const provider = providerSelect?.value || 'custom';
        
        if (!provider) {
          alert('Please select a provider first');
          return;
        }
        
        // Create new account field
        const accountDiv = document.createElement('div');
        accountDiv.className = `provider-account ${provider}`;
        accountDiv.dataset.provider = provider;
        
        accountDiv.innerHTML = `
          <div class="account-header">
            <span class="account-name">${provider} Account</span>
            <button type="button" class="remove-account-btn">×</button>
          </div>
          <div class="account-config">
            <input type="text" class="api-key-input" placeholder="API Key" />
            <input type="text" class="base-url-input" placeholder="Base URL" />
            <select class="model-select">
              <option value="">Select model...</option>
            </select>
          </div>
        `;
        
        // Add to the form (append after existing accounts)
        const accountsContainer = addProviderForm.querySelector('.accounts-container') || addProviderForm;
        accountsContainer.appendChild(accountDiv);
        
        // Set focus on API key input
        const apiInput = accountDiv.querySelector('.api-key-input');
        if (apiInput) apiInput.focus();
        
        // Handle remove button
        const removeBtn = accountDiv.querySelector('.remove-account-btn');
        removeBtn.addEventListener('click', () => {
          accountDiv.remove();
        });
      });
    }
  };

  addProviderSectionCleanup();

  // Provider card collapsing: keep only first 3, make compact with green connected styling
  const PROVIDER_ORDER = ['magpie', 'openrouter', 'tokens_bd', 'custom'];
  const MAX_VISIBLE_CARDS = 3;

  const collapseProviderCards = (currentCards) => {
    if (currentCards.length <= MAX_VISIBLE_CARDS) {
      // No collapsing needed, just make them compact
      currentCards.forEach(card => {
        card.setCompactState(true);
        card.showCompactInfo();
      });
      return currentCards;
    }

    // Keep only the first MAX_VISIBLE_CARDS cards
    const keptCards = currentCards.slice(0, MAX_VISIBLE_CARDS);
    const removedCards = currentCards.slice(MAX_VISIBLE_CARDS);

    // Remove later configured cards from DOM
    removedCards.forEach(card => {
      if (card.element && card.element.parentNode) {
        card.element.parentNode.removeChild(card.element);
      }
    });

    // Make kept cards compact with green status styling
    keptCards.forEach(card => {
      card.setCompactState(true);
      card.showCompactInfo();
      card.updateStatusStyle('connected');
    });

    return keptCards;
  };

  // Initialize on settings page load
  const initializeProviderCollapse = () => {
    const providerCards = document.querySelectorAll('.provider-card:not(.custom-prov-card)');
    const cardsArray = Array.from(providerCards);

    // Filter to only visible providers in order
    const visibleCards = cardsArray.filter(card => {
      const providerName = card.dataset.provider || '';
      return PROVIDER_ORDER.includes(providerName);
    });

    collapseProviderCards(visibleCards);
  };

  initializeProviderCollapse();

  const update = (state: AppState): void => {
    lastState = state;
    const snap = state.snapshot;
    const canCall = state.connected && !state.standalone;
    const writeBusy = isWriteInFlight(state);

    const gemini = snap?.config.providers.gemini;
    const geminiConfigured = gemini?.api_key_configured === true;
    const geminiEnabledList = gemini?.enabled_models ?? DEFAULT_ENABLED_MODELS;
    const geminiEnabledSet = new Set(geminiEnabledList);
    currentGeminiEnabledSet = geminiEnabledSet;
    const geminiMergedItems: ModelChipItem[] = [
      ...geminiChipItems,
      ...geminiEnabledList
        .filter((id) => !geminiCuratedIds.has(id))
        .map(
          (id): ModelChipItem => ({
            id,
            label: id,
            extraClass: "is-custom",
            tooltip: { kind: "info", content: { title: id, desc: "Custom model ID" } },
          }),
        ),
    ];

    geminiKeySection.update({
      configured: geminiConfigured,
      apiKeyHint: gemini?.api_key_hint ?? null,
      keyEditOpen: state.geminiKeyEditOpen,
      clearConfirmOpen: state.clearConfirmOpen,
      canCall,
      writeBusy,
      saving: state.saving,
      testing: state.testing,
      clearing: state.clearing,
      draft: state.apiKeyDraft,
      feedback: state.keyFeedback,
    });
    geminiChipStrip.update({
      visible: geminiConfigured,
      items: geminiMergedItems,
      enabledIds: geminiEnabledSet,
      canCall,
      writeBusy,
      feedback: state.modelFeedback,
    });

    const sidecarHealthy =
      state.sidecarStatus !== "session_expired" && state.sidecarStatus !== "disconnected";
    antigravityCard.update(
      snap?.antigravity_subscription,
      sidecarHealthy ? snap?.antigravity_subscription_state : null,
    );
    codexCard.update(state, writeBusy);

    const ollama = snap?.config.providers.ollama;
    const ollamaConfigured = ollama?.api_key_configured === true;
    const ollamaEnabledList = ollama?.enabled_models ?? DEFAULT_ENABLED_OLLAMA_MODELS;
    const ollamaEnabledSet = new Set(ollamaEnabledList);
    currentOllamaEnabledSet = ollamaEnabledSet;
    const ollamaMergedItems: ModelChipItem[] = [
      ...ollamaChipItems,
      ...ollamaEnabledList
        .filter((id) => !ollamaCuratedIds.has(id))
        .map(
          (id): ModelChipItem => ({
            id,
            label: id,
            extraClass: "is-custom",
            tooltip: { kind: "info", content: { title: id, desc: "Custom model ID" } },
          }),
        ),
    ];

    ollamaKeySection.update({
      configured: ollamaConfigured,
      apiKeyHint: ollama?.api_key_hint ?? null,
      keyEditOpen: state.ollamaKeyEditOpen,
      clearConfirmOpen: state.ollamaClearConfirmOpen,
      canCall,
      writeBusy,
      saving: state.ollamaSaving,
      testing: state.ollamaTesting,
      clearing: state.ollamaClearing,
      draft: state.ollamaApiKeyDraft,
      feedback: state.ollamaKeyFeedback,
    });
    ollamaChipStrip.update({
      visible: ollamaConfigured,
      items: ollamaMergedItems,
      enabledIds: ollamaEnabledSet,
      canCall,
      writeBusy,
      feedback: state.ollamaModelFeedback,
    });

    ollamaLimitsView.update(
      ollamaConfigured &&
        state.sidecarStatus !== "session_expired" &&
        state.sidecarStatus !== "disconnected",
      snap?.ollama_balance,
    );

    openRouterCard.update(state, writeBusy);
    openCodeGoCard.update(isWriteInFlight(state, true));
    ollamaLocalCard.update(state, writeBusy);
    customProvidersSection.update(state, writeBusy);
    providerAccountsSection.update(state);
    advSection.update(state, writeBusy);

    const openRouter = snap?.config.providers.openrouter;
    const ollamaLocal = snap?.config.providers.ollama_local;
    const visibility: Record<AddableProviderId, boolean> = {
      gemini:
        expandedProviders.has("gemini") ||
        geminiConfigured ||
        state.geminiKeyEditOpen ||
        state.apiKeyDraft.trim().length > 0 ||
        state.saving ||
        state.testing ||
        state.clearing ||
        state.keyFeedback !== null ||
        state.modelFeedback !== null,
      codex:
        expandedProviders.has("codex") ||
        snap?.config.providers.codex.authenticated === true ||
        state.codexBusy ||
        state.codexTesting ||
        state.codexAuthorizeUrl !== null ||
        state.codexManualFallbackOpen ||
        state.codexFeedback !== null ||
        state.codexModelFeedback !== null,
      ollama:
        expandedProviders.has("ollama") ||
        ollamaConfigured ||
        state.ollamaKeyEditOpen ||
        state.ollamaApiKeyDraft.trim().length > 0 ||
        state.ollamaSaving ||
        state.ollamaTesting ||
        state.ollamaClearing ||
        state.ollamaKeyFeedback !== null ||
        state.ollamaModelFeedback !== null,
      openrouter:
        expandedProviders.has("openrouter") ||
        openRouter?.api_key_configured === true ||
        (snap?.config.providers.openrouter_accounts?.length ?? 0) > 0 ||
        state.openrouterKeyEditOpen === true ||
        (state.openrouterApiKeyDraft ?? "").trim().length > 0 ||
        state.openrouterSaving === true ||
        state.openrouterTesting === true ||
        state.openrouterClearing === true ||
        state.openrouterKeyFeedback != null ||
        state.openrouterModelFeedback != null,
      "tokens_bd":
        expandedProviders.has("tokens_bd") ||
        (snap?.config.providers.tokens_bd_accounts?.length ?? 0) > 0 ||
        state.tokensBdKeyEditOpen === true ||
        (state.tokensBdApiKeyDraft ?? "").trim().length > 0 ||
        state.tokensBdSaving === true ||
        state.tokensBdTesting === true ||
        state.tokensBdClearing === true ||
        state.tokensBdKeyFeedback != null ||
        state.tokensBdModelFeedback != null,
      "opencode-go":
        expandedProviders.has("opencode-go") ||
        state.openCodeGoConfigured === true ||
        state.openCodeGoEnabled === true,
      "ollama-local":
        expandedProviders.has("ollama-local") ||
        ollamaLocal?.enabled === true ||
        (ollamaLocal?.enabled_models.length ?? 0) > 0 ||
        (state.ollamaLocalModels?.length ?? 0) > 0 ||
        state.ollamaLocalBusy === true ||
        state.ollamaLocalTesting === true ||
        state.ollamaLocalFeedback != null ||
        state.ollamaLocalModelFeedback != null,
    };

    geminiKeySection.root.hidden = !visibility.gemini;
    codexCard.root.hidden = !visibility.codex;
    ollamaKeySection.root.hidden = !visibility.ollama;
    openRouterCard.root.hidden = !visibility.openrouter;
    openCodeGoCard.root.hidden = !visibility["opencode-go"];
    ollamaLocalCard.root.hidden = !visibility["ollama-local"];

    const configuredMap: Record<AddableProviderId, boolean> = {
      gemini: geminiConfigured,
      codex: snap?.config.providers.codex.authenticated === true,
      ollama: ollamaConfigured,
      openrouter: openRouter?.api_key_configured === true,
      "tokens_bd": snap?.config.providers.tokens_bd?.api_key_configured === true,
      "opencode-go": state.openCodeGoConfigured === true || state.openCodeGoEnabled === true,
      "ollama-local": ollamaLocal?.enabled === true,
    };

    const openRouterChoice = addProviderBtns.get("openrouter");
    if (openRouterChoice) openRouterChoice.hidden = visibility.openrouter;
    const customChoice = addProviderBtns.get("custom");
    if (customChoice) customChoice.hidden = false;
    for (const id of ["magpie", "tokens-bd"] as const) {
      const btn = addProviderBtns.get(id);
      if (btn) btn.hidden = false;
    }
    for (const id of ["gemini", "codex", "ollama", "ollama-local", "opencode-go"] as const) {
      const cancelBtn = cancelAddBtns.get(id);
      if (cancelBtn) cancelBtn.hidden = !expandedProviders.has(id) || configuredMap[id];
    }
    const openRouterCancelBtn = cancelAddBtns.get("openrouter");
    if (openRouterCancelBtn) {
      openRouterCancelBtn.hidden = !expandedProviders.has("openrouter") || configuredMap.openrouter;
    }
    addProviderWrap.hidden = false;
  };

  return {
    root,
    providerStack,
    openCodeGo: openCodeGoCard,
    update,
    clearKeyInputDom: () => geminiKeySection.clearKeyInputDom(),
    focusKeyInput: () => geminiKeySection.focusKeyInput(),
    clearCodexManualInputDom: () => codexCard.clearManualInputDom(),
    clearOllamaKeyInputDom: () => ollamaKeySection.clearKeyInputDom(),
    focusOllamaKeyInput: () => ollamaKeySection.focusKeyInput(),
    clearOpenRouterKeyInputDom: () => openRouterCard.clearKeyInputDom(),
    focusOpenRouterKeyInput: () => openRouterCard.focusKeyInput(),
    closeOpenRouterTray: () => openRouterCard.closeTray(),
    destroy: () => {
      antigravityCard.destroy();
      geminiChipStrip.destroy();
      codexCard.destroy();
      ollamaChipStrip.destroy();
      ollamaLimitsView.destroy();
      openRouterCard.destroy();
      openCodeGoCard.destroy();
      ollamaLocalCard.destroy();
    },
  };
}
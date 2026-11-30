export function startupFailure(error, snapshot) {
  return { snapshot, noData: !snapshot, message: `Unable to load quota data: ${error}` };
}

export function createProviderLoader({onboarding, providers, configError, loading, invoke, mountProviders,
                                      applySettings, redraw, showToast, createElement, isDisposed}) {
  let providerLoad = 0;
  let configLoaded = false;
  async function loadProviders() {
    const request = ++providerLoad;
    const hadConsent = configLoaded && !onboarding.hidden;
    let configReceived = false;
    try {
      const config = await invoke('get_provider_config');
      if (isDisposed() || request !== providerLoad) return;
      configReceived = true;
      const save = async providers => { await invoke('configure_providers', { providers }); };
      const saved = async () => {
        if (!onboarding.hidden) await loadProviders();
        try { await invoke('refresh_now'); } catch (error) { showToast(String(error)); }
      };
      onboarding.hidden = config.initialized;
      providers.hidden = !config.initialized;
      configLoaded = true;
      if (!config.initialized) mountProviders(onboarding, config, save, saved);
      applySettings();
      configError.hidden = true;
    } catch (error) {
      if (isDisposed() || request !== providerLoad) return;
      const message = configReceived
        ? `Provider settings loaded but could not be applied: ${error}`
        : `Unable to load provider settings: ${error}`;
      if (configReceived) {
        loading?.remove();
        if (hadConsent) {
          onboarding.hidden = false;
          providers.hidden = true;
        }
        redraw();
      } else if (!configLoaded) {
        onboarding.hidden = true;
        providers.hidden = false;
        redraw();
      }
      const detail = createElement('p');
      detail.textContent = message;
      detail.title = message;
      const retry = createElement('button');
      retry.textContent = 'Retry';
      retry.onclick = () => {
        detail.textContent = 'Loading provider settings…';
        detail.removeAttribute('title');
        retry.remove();
        return loadProviders();
      };
      configError.replaceChildren(detail, retry);
      configError.hidden = false;
      showToast(message);
    }
  }
  return loadProviders;
}

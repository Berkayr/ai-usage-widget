export function startupFailure(error, snapshot) {
  return { snapshot, noData: !snapshot, message: `Unable to load quota data: ${error}` };
}

export function createProviderLoader({onboarding, providers, configError, loading, invoke, mountProviders,
                                      applySettings, redraw, showToast, createElement, isDisposed}) {
  let providerLoad = 0;
  let configLoaded = false;
  async function loadProviders() {
    const request = ++providerLoad;
    let configReceived = false;
    configError.hidden = true;
    loading.textContent = 'Loading provider settings…';
    try {
      const config = await invoke('get_provider_config');
      if (isDisposed() || request !== providerLoad) return;
      configReceived = true;
      const save = async providers => { await invoke('configure_providers', { providers }); };
      const saved = async () => {
        if (!onboarding.hidden) await loadProviders();
        try { await invoke('refresh_now'); } catch (error) { showToast(String(error)); }
      };
      const needsConsent = config.initialized === false;
      onboarding.hidden = !needsConsent;
      providers.hidden = needsConsent;
      configLoaded = true;
      if (needsConsent) mountProviders(onboarding, config, save, saved);
      applySettings();
    } catch (error) {
      if (isDisposed() || request !== providerLoad) return;
      const message = configReceived
        ? `Provider settings loaded but could not be applied: ${error}`
        : `Unable to load provider settings: ${error}`;
      if (configReceived || !configLoaded) redraw();
      const detail = createElement('p');
      detail.textContent = message;
      detail.title = message;
      const retry = createElement('button');
      retry.textContent = 'Retry';
      retry.onclick = loadProviders;
      configError.replaceChildren(detail, retry);
      configError.hidden = false;
      showToast(message);
    } finally {
      if (request === providerLoad && !isDisposed()) loading.textContent = '';
    }
  }
  return loadProviders;
}

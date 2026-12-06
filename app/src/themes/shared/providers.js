import { providerLogo } from '../../icons/provider-logos.js';

const providerLabels = { claude: 'Claude Code', codex: 'Codex', gemini: 'Antigravity (Gemini)', copilot: 'GitHub Copilot', openrouter: 'OpenRouter', deepseek: 'DeepSeek', jetbrains: 'JetBrains AI', zai: 'Z.ai GLM Coding Plan', moonshot: 'Moonshot / Kimi', siliconflow: 'SiliconFlow', openai_admin: 'OpenAI API spend', anthropic_admin: 'Anthropic API spend' };
const cliSetup = {
  claude: 'Set up Claude Code (claude) and sign in to create your local credentials.',
  codex: 'Install Codex CLI (codex) and sign in.',
  gemini: 'Install Antigravity CLI (agy), sign in and refresh.',
  copilot: 'Install GitHub CLI (gh) and sign in.',
};

// Common consent/settings surface; provider text uses DOM text nodes.
export function mountProviders(parent, config, save, onSaved = () => {}) {
  parent.replaceChildren();
  const heading = document.createElement('h3');
  heading.textContent = config.initialized ? 'Choose what to track' : 'Choose what to track to get started';
  parent.append(heading);
  if (!config.initialized) {
    const note = document.createElement('p');
    note.className = 'setting-note';
    note.textContent = 'Select the tools you have set up. You can add providers later in Settings → Providers.';
    parent.append(note);
  }
  const choices = document.createElement('div');
  choices.className = 'provider-choices'; parent.append(choices);
  const checks = [];
  for (const [id, provider] of Object.entries(config.providers)) {
    if (!(id in config.disclosures)) continue;
    const label = document.createElement('label');
    label.className = 'provider-choice';
    const input = document.createElement('input');
    input.type = 'checkbox';
    input.checked = config.initialized && provider.enabled;
    const text = document.createElement('span');
    const name = document.createElement('strong');
    name.textContent = `${providerLabels[id] || id}${config.detected[id] ? ' (detected)' : ''}`;
    const description = document.createElement('small');
    description.textContent = config.disclosures[id];
    text.append(name, description);
    if (!config.detected[id] && Object.hasOwn(cliSetup, id)) {
      const setup = document.createElement('small');
      setup.textContent = cliSetup[id];
      text.append(setup);
    }
    label.append(input);
    const logo = providerLogo(id);
    if (logo) label.insertAdjacentHTML('beforeend', logo);
    label.append(text); choices.append(label); checks.push([id, input]);
  }
  const status = document.createElement('p');
  status.className = 'setting-note'; status.setAttribute('role', 'status');
  const button = document.createElement('button');
  button.textContent = config.initialized ? 'Save providers' : 'Start';
  button.onclick = async () => {
    if (button.disabled) return;
    const selected = checks.filter(([, input]) => input.checked).map(([id]) => id);
    button.disabled = true;
    for (const [, input] of checks) input.disabled = true;
    status.textContent = 'Saving provider choices…';
    try {
      await save(selected);
      status.textContent = 'Provider choices saved.';
      await onSaved();
    } catch (error) { status.textContent = `Unable to save provider choices: ${error}`; }
    finally {
      button.disabled = false;
      for (const [, input] of checks) input.disabled = false;
    }
  };
  const actions = document.createElement('div');
  actions.className = 'provider-consent-actions';
  actions.append(button, status); parent.append(actions);
}

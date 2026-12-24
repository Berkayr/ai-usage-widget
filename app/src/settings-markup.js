export const settingsMarkup = `
  <section class="settings" id="settings">
    <header>
      <strong>AI USAGE · SETTINGS</strong>
      <button id="close-settings" aria-label="Close">×</button>
    </header>
    <fieldset>
      <legend>Providers &amp; privacy</legend>
      <div id="provider-settings">
      </div>
    </fieldset>
    <fieldset>
      <legend>About / Diagnostics</legend>
      <p id="runtime-diagnostics" class="setting-note" role="status">Collector diagnostics are available in the desktop app.</p>
      <label class="toggle-setting" id="native-collector-row">Built-in collector<input id="native-collector" type="checkbox"></label>
    </fieldset>
    <fieldset class="theme-section">
      <legend class="sr-only">Choose a theme</legend>
      <div class="theme-picker" id="theme-picker">
      </div>
    </fieldset>
    <fieldset class="look-section">
      <legend>Look</legend>
      <label>Color mode<select id="color-mode">
          <option value="calm">Calm</option>
          <option value="vivid">Vivid</option>
          <option value="mono">Mono</option>
        </select>
      </label>
      <label>Dot count<output id="dot-count-out"></output><input id="dot-count" type="range" min="10" max="30" step="10">
      </label>
      <label class="toggle-setting">Match physical size across monitors<input id="match-physical-size" type="checkbox">
      </label>
      <label>Accent edge<select id="accent-edge">
          <option value="off">Off</option>
          <option value="auto">Auto</option>
          <option value="left">Left</option>
          <option value="right">Right</option>
        </select>
      </label>
    </fieldset>
    <label>Appearance<select id="appearance">
        <option value="auto">Auto</option>
        <option value="light">Light</option>
        <option value="dark">Dark</option>
      </select>
    </label>
    <label>Palette<select id="palette">
      </select>
    </label>
    <label>Accent color<input id="accent" type="color">
    </label>
    <label>Background color<input id="background" type="color">
    </label>
    <label>Widget opacity <output id="widget-out">
      </output>
      <input id="widget-opacity" type="range" min="20" max="100">
    </label>
    <label>Background opacity <output id="background-out">
      </output>
      <input id="background-opacity" type="range" min="0" max="100">
    </label>
    <label>Fine-tune <output id="scale-out">
      </output>
      <input id="scale" type="range" min="50" max="150" step="1">
    </label>
    <div class="scale-presets">${
      [[ 'Small', 255 ], [ 'Medium', 340 ], [ 'Large', 425 ],
      [ 'X-Large', 680 ], [ '2X-Large', 850 ]]
      .map(([ label, value ]) =>
      `<button data-size="${label}" aria-pressed="false">${
        label}<small>${value} px</small>
      </button>`).join('')}</div>
    <label>Position<select id="position">
        <option>Top right</option>
        <option>Bottom right</option>
        <option>Top left</option>
        <option>Bottom left</option>
        <option>Free</option>
      </select>
    </label>
    <label class="toggle-setting">Fit height to content<input id="fit-height" type="checkbox">
    </label>
    <label class="toggle-setting">Show all limits<input id="show-extra-windows" type="checkbox">
    </label>
    <label class="toggle-setting">Hide account details<input id="hide-account" type="checkbox"></label>
    <label class="toggle-setting">Show service status badges<input id="status-badge-enabled" type="checkbox"></label>
    <label class="toggle-setting">Show time to limit<input id="show-forecast" type="checkbox"></label>
    <label class="toggle-setting">Show even-pace marker<input id="show-pace-marker" type="checkbox"></label>
    <label class="toggle-setting">Show pace difference<input id="show-pace-delta" type="checkbox"></label>
    <label class="toggle-setting">Show local reset time<input id="local-reset-time" type="checkbox"></label>
    <label class="toggle-setting">Start at login<input id="start-at-login" type="checkbox" disabled>
    </label>
    <label class="toggle-setting">Tray icon<input id="tray-enabled" type="checkbox"></label>
    <label>Tray provider<select id="tray-provider"><option value="auto">Auto</option></select></label>
    <label>Tray style<select id="tray-style">
        <option value="percent">Percent</option>
        <option value="ring">Ring</option>
      </select>
    </label>
    <label class="toggle-setting">Hide desktop widget (tray only)<input id="tray-hide-widget" type="checkbox"></label>
    <p id="autostart-status" class="setting-note" role="status" hidden>
    </p>
    <section id="linux-settings" hidden>
      <fieldset class="desktop-settings" id="desktop-layer" hidden>
        <legend>Desktop layer</legend>
        <label>Layer<select id="linux-layer">
            <option value="top">Above windows</option>
            <option value="bottom">On desktop</option>
          </select>
        </label>
        <label>Margin <output id="linux-margin-out">
          </output>
          <input id="linux-margin" type="range" min="0" max="64" step="1">
        </label>
        <label>Monitor<select id="linux-monitor">
            <option value="">Auto</option>
          </select>
        </label>
      </fieldset>
      <p id="desktop-layer-unavailable" class="setting-note" hidden>Desktop layer controls require layer-shell support. Use your desktop's panel integration for a fixed position.</p>
    </section>
    <fieldset class="taskbar-settings" id="taskbar-settings">
      <legend>Taskbar strip</legend>
      <label class="toggle-setting">Enable taskbar strip<input id="taskbar-enabled" type="checkbox">
      </label>
      <div class="taskbar-providers">
        <label class="toggle-setting">Claude<input type="checkbox" data-taskbar-provider="claude">
        </label>
        <label class="toggle-setting">Codex<input type="checkbox" data-taskbar-provider="codex">
        </label>
        <label class="toggle-setting">Gemini<input type="checkbox" data-taskbar-provider="gemini">
        </label>
        <label class="toggle-setting">Copilot<input type="checkbox" data-taskbar-provider="copilot">
        </label>
      </div>
      <label>Style<select id="taskbar-style">
          <option value="transparent">Transparent</option>
          <option value="chip">Chip</option>
        </select>
      </label>
      <label>Theme<select id="taskbar-theme">
          <option value="auto">Auto</option>
          <option value="light">Light</option>
          <option value="dark">Dark</option>
        </select>
      </label>
      <label>Quota window<select id="taskbar-window">
          <option value="session">Session</option>
          <option value="weekly">Weekly</option>
          <option value="both">Both</option>
        </select>
      </label>
      <label class="toggle-setting">Show mini bars<input id="taskbar-bars" type="checkbox">
      </label>
    </fieldset>
  </section>
`;

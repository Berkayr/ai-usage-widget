const view = new URLSearchParams(location.search);
if (view.has('settings')) await import('./settings-window.js');
else if (view.has('tray-popup')) await (await import('./tray-popup.js')).mountTrayPopup();
else await import('./main.js');

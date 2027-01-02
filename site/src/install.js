// How to install the web app, drawn: one frame for each step, and its words below it. data-allow is what somebody presses there.
const icon = '<img src="/apple-touch-icon.png" width="44" height="44" alt="">';
const share = '<svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M10 12V2.5M6.8 5.5 10 2.5l3.2 3M6 8.5H4.5v9h11v-9H14"/></svg>';
const down = '<svg viewBox="0 0 20 20" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M10 6v6M7.5 9.8 10 12.3l2.5-2.5M6.5 17h7M3 3.5h14v10.5H3z"/></svg>';
const talk = '<div class="talk"><b># general</b><i></i><i></i><i></i><i></i></div>';
const banner = `<div class="banner">${icon}<span><b>Fleur Daniëls in #general</b>@sanne could you read the release notes?</span></div>`;
const rows = (list, press) => `<ul class="sheet">${list.map(t => `<li${t === press ? ' data-allow' : ''}>${t}</li>`).join('')}</ul>`;
const home = `<div class="home">${'<i></i>'.repeat(7)}<span data-allow>${icon}moot</span></div>`;
const url = (extra = '') => `<div class="url"><span>chat.example.com</span>${extra}</div>`;
const press = html => `<span class="press" data-allow>${html}</span>`;
const ask = (title, yes) => `<div class="ask">${icon}<b>${title}</b><p><span>Cancel</span><span data-allow>${yes}</span></p></div>`;
const dock = `<div class="dock"><i></i><i></i><span>${icon}</span><i></i></div>`;

const film = (key, title, look, frames) => `<figure class="scene film ${look}" data-scene="${key}"><figcaption><b>${title}</b><button data-play class="js">Play again</button></figcaption>
  <ol>${frames.map(([screen, words], i) => `<li class="step frame" data-i="${i}"><div class="screen" aria-hidden="true">${screen}</div><p><b>${i + 1}</b>${words}</p></li>`).join('')}</ol></figure>`;

export const iphone = film('iphone', 'On an iPhone or iPad', 'phones', [
  [`${talk}${url(press(share))}`, 'Open your moot in Safari and press <b>Share</b>. Don’t you see it? Press ••• first.'],
  [`${talk}${rows(['Copy', 'Add to Bookmarks', 'Add to Home Screen'], 'Add to Home Screen')}`, 'Choose <b>Add to Home Screen</b>. Leave <b>Open as Web App</b> on, and press <b>Add</b>.'],
  [home, 'Open moot from your Home Screen.'],
  [`${talk}${banner}`, 'In moot, go to Settings, Notifications, and turn on <b>On this device</b>.'],
]);
export const android = film('android', 'On Android, with Chrome', 'phones', [
  [`${url(press('⋮'))}${talk}`, 'Open your moot in Chrome and press <b>⋮</b>.'],
  [`${url('⋮')}${talk}${rows(['New tab', 'History', 'Add to home screen'], 'Add to home screen')}`, 'Choose <b>Add to home screen</b>, and then <b>Install</b>.'],
  [home, 'Open moot from your home screen.'],
  [`${talk}${banner}`, 'In moot, go to Settings, Notifications, and turn on <b>On this device</b>.'],
]);
export const mac = film('mac', 'On a Mac, with Safari', 'desks', [
  [`<div class="menubar"><b>Safari</b><b>File</b><b>Edit</b></div>${talk}${rows(['New Window', 'Share', 'Add to Dock…'], 'Add to Dock…')}`, 'Open your moot in Safari. In the menu bar choose <b>File</b>, then <b>Add to Dock</b>.'],
  [`${url()}${talk}${ask('Add to Dock', 'Add')}`, 'Press <b>Add</b>. moot is now in your Dock.'],
  [`<div class="window"><p><i></i><i></i><i></i>moot</p>${talk}</div>${dock}${banner}`, 'Open it there. Then go to Settings, Notifications, and turn on <b>On this device</b>.'],
]);
export const windows = film('windows', 'On Windows or Linux, with Chrome', 'desks', [
  [`${url(press(down))}${talk}`, 'Open your moot in Chrome. Press the <b>install</b> icon at the end of the address bar.'],
  [`${url(down)}${talk}${ask('Install app', 'Install')}`, 'Press <b>Install</b>.'],
  [`<div class="window"><p>moot<span>– □ ×</span></p>${talk}</div>${dock}${banner}`, 'moot opens in a window of its own. Go to Settings, Notifications, and turn on <b>On this device</b>.'],
]);

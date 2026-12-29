// Saved entries that this version cannot read stay in the settings file until the user deletes them here.
export function unreadableNotice(key, name, {reason, getDraft, discard}) {
  const element = document.createElement('div');
  element.className = 'unreadable-notice';
  element.dataset.unreadable = key;
  const text = document.createElement('p');
  text.setAttribute('role', 'status');
  const confirm = document.createElement('div');
  confirm.textContent = `Delete these ${name} from the settings file? `;
  const button = (label, handler, target) => {
    const el = document.createElement('button');
    el.type = 'button';
    el.textContent = label;
    el.onclick = handler;
    target.append(el);
    return el;
  };
  element.append(text);
  const remove = button(`Delete unreadable ${name}`, () => { confirm.hidden = false; }, element);
  button('Delete permanently', () => { confirm.hidden = true; discard(key); }, confirm);
  button('Keep', () => { confirm.hidden = true; }, confirm);
  element.append(confirm);
  function render() {
    const found = reason(), discarded = !!getDraft().discardUnreadable?.includes(key);
    element.hidden = !found && !discarded;
    remove.hidden = discarded;
    if (element.hidden || discarded) confirm.hidden = true;
    const message = element.hidden ? ''
      : discarded ? `The unreadable ${name} will be deleted when you save. Revert keeps them.`
      : `These saved ${name} could not be read: ${found}. They stay in the settings file until you delete them.`;
    if (text.textContent !== message) text.textContent = message;
  }
  confirm.hidden = true;
  element.hidden = true;
  return {element, render};
}

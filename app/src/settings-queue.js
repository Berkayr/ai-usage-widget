const labels = {pending: 'Pending', running: 'Running', finished: 'Finished'};
const results = {
  succeeded: 'Succeeded',
  failed: 'Failed',
  'launch-error': 'Could not start',
  interrupted: 'Interrupted. Check the command before submitting it again.'
};
const providers = {claude: 'Claude', codex: 'Codex'};
const time = value => new Date(value).toLocaleString();

export function mountQueue(section, read) {
  section.insertAdjacentHTML('beforeend', `
<p class="setting-note">Add or remove jobs with <code>python3 -m quotacore queue</code>.</p>
<button type="button" id="queue-refresh">Refresh queue</button>
<p id="queue-status" role="status"></p>
<p id="queue-next"></p>
<ul id="queue-jobs" aria-label="Queued commands"></ul>`);
  const button = section.querySelector('#queue-refresh');
  const status = section.querySelector('#queue-status');
  const next = section.querySelector('#queue-next');
  const list = section.querySelector('#queue-jobs');

  async function refresh() {
    if (button.disabled) return;
    button.disabled = true;
    status.textContent = 'Loading queue…';
    try {
      const {counts, next_at, jobs} = await read();
      status.textContent = Object.entries(labels).map(([id, label]) => `${label} ${counts[id]}`).join(' · ');
      next.textContent = next_at ? `Next estimated eligibility ${time(next_at)}`
          : counts.pending ? 'Next estimated eligibility is unavailable.' : '';
      list.replaceChildren(...jobs.map(job => {
        const row = document.createElement('li');
        const detail = [labels[job.state], providers[job.provider], `ID ${job.id}`];
        if (job.result) detail.push(results[job.result]);
        if (job.exit_code !== null) detail.push(`Exit code ${job.exit_code}`);
        if (job.next_at) detail.push(`Estimated eligibility ${time(job.next_at)}`);
        row.textContent = detail.join(' · ');
        return row;
      }));
    } catch {
      status.textContent = 'Queue unavailable. Try refreshing.';
      next.textContent = '';
      list.replaceChildren();
    } finally {
      button.disabled = false;
    }
  }

  button.onclick = refresh;
  return {refresh};
}

"""Compare the Rust core with the Python core: python3 tests/parity/run.py <binary> [name filter].

The binary must be built with `cargo build -p quotacore --features test-hooks`. Everything runs in
temporary homes with fake programs and a local server; no real account or network is used.
"""
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import cases_commands
import cases_history
import cases_providers
import cases_quote
from harness import main

if __name__ == "__main__":
    binary, wanted = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else ""
    everything = [*cases_providers.cases(), *cases_commands.cases(), *cases_history.cases(), *cases_quote.cases()]
    selected = [case for case in everything if wanted in case.name]
    selected = selected[::int(os.environ.get("PARITY_EVERY", 1))]
    sys.exit(main(selected, str(Path(binary).resolve())))

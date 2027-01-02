abi <abi/4.0>,
include <tunables/global>

profile pirap-lab /usr/local/bin/pirap-lab flags=(unconfined) {
  userns,
  include if exists <local/pirap-lab>
}

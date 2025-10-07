- Build an MCP that will get data from the Alloy docs?
- can i build a CLI tool for this? For example, to run the keystore functions?
- can the CLI be installed directly into my own laptop so I can use it without running the program itself?
- How to write typical CLI documentation? Add a --help flag that shows all the commands. Currently the help CLI is just the stock version. I need to modify it to actually reflect the code.

- Cargo command to reinstall CLI:
  `cargo install --path . --force`

TODO:

- Make a progress bar or something for the liquidity pair search
- Batch call the RPC calls
- perhaps some way to speed up development process by not having to cargo install every time

Pool filtering:

- Composite Score. It be nice to have some metric that scores the value of the pool like Elon has the idiot index.
  - For example, Score = (Fees/TVL_daily × 0.6) + (Volume/TVL × 0.3) + (Age factor × 0.1)

WETH/TAIRO:
Original Investment: $9.78
Token ID: 3886848 
Pool Address: 0xdA6cD43693fB69f6048FeE311347407506F9D196


REMEMBER!! -->>> OKX doesn't work in the Philippines so need the VPN. 



kss@KSS ~/c/apogee (main)> fly machine run -a apogee registry.fly.io/apogee:updated-entrypoint -- lp rebalancer --token-id 3883340 --pool-address 0x9144A6e8ad6f56db96daC444eB173831660Ba3e5

// Comand to set my keystore file as an env var so I don't have to upload it to fly.io
kss@KSS ~/c/apogee (main)> fly secrets set KEYSTORE_JSON="$(cat keystore/apogee.json | base64 -w 0)" -a apogee


// Docker command
docker build -t registry.fly.io/apogee:v$(date +%Y%m%d_%H%M%S) .


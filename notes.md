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

2025-09-18T07:34:23Z app[0805e6eb61d798] sin [info]Stop loss triggered. Closing position...
2025-09-18T07:34:31Z app[0805e6eb61d798] sin [info]Decrease liquidity - TX: 0xebfd89e85821f22dc4907b9fd9cda0f8a0fe19edcc9ec46f16be524892738f13, Amount0: 0, Amount1: 58040169298200932540, Gas: 156954, Success: true
2025-09-18T07:34:32Z app[0805e6eb61d798] sin [info]Collect fees - TX: 0xf87a5db09ebbd28a39177fb4fa416e02ec43d4a9d5bf9102a668cb0af0927695, Token0: 303448534937831, Token1: 65908535843594789523, Gas: 83926, Success: true
2025-09-18T07:34:32Z app[0805e6eb61d798] sin [info]Trading away shitcoin: 0x9d5C1C400DC828a3409F9C209B83fF51A65d2A0E
2025-09-18T07:34:32Z app[0805e6eb61d798] sin [info]Executing Swap...
2025-09-18T07:34:33Z app[0805e6eb61d798] sin [info]Insufficient allowance, approving tokens...
2025-09-18T07:34:34Z app[0805e6eb61d798] sin [info]Allowance not yet updated (current: 0, required: 54369820493223377). Retrying... (Attempt 1/10)
2025-09-18T07:34:36Z app[0805e6eb61d798] sin [info]Allowance updated successfully after 2 attempts.
2025-09-18T07:34:36Z app[0805e6eb61d798] sin [info]Approval tx: 0xe48137c10701045c01850abd9a460804ac71b3d4066bda68daf9d0131eaeec0a
2025-09-18T07:34:36Z app[0805e6eb61d798] sin [info]Building swap transaction...
2025-09-18T07:34:37Z app[0805e6eb61d798] sin [info]Sending transaction...
2025-09-18T07:34:45Z app[0805e6eb61d798] sin [info]Swap Tx Hash: 0x394e7fa6b2173dbb667adafcde9ca1d27624bf8713e1b3133b52ed174c0705aa
2025-09-18T07:34:45Z app[0805e6eb61d798] sin [info]Transaction not found or still processing (Attempt 1/20)
2025-09-18T07:34:50Z app[0805e6eb61d798] sin [info]Transaction successful!
2025-09-18T07:34:50Z app[0805e6eb61d798] sin [info]From: TAIRO - Amount: 54369820493223377
2025-09-18T07:34:50Z app[0805e6eb61d798] sin [info]To: USDC - Amount: 7246
2025-09-18T07:34:50Z app[0805e6eb61d798] sin [info]Transaction Fee:
2025-09-18T07:34:50Z app[0805e6eb61d798] sin [info]Swap status: Success
2025-09-18T07:34:50Z app[0805e6eb61d798] sin [info]Burning NFT...
2025-09-18T07:34:51Z app[0805e6eb61d798] sin [info]Attempt 1: Burn transaction failed with error: server returned an error response: error code -32000: nonce too low: next nonce 125, tx nonce 123
2025-09-18T07:34:51Z app[0805e6eb61d798] sin [info]Waiting 2 seconds before retry...
2025-09-18T07:34:54Z app[0805e6eb61d798] sin [info]Attempt 2: Burn transaction failed with error: server returned an error response: error code -32000: nonce too low: next nonce 125, tx nonce 124
2025-09-18T07:34:54Z app[0805e6eb61d798] sin [info]Waiting 2 seconds before retry...
2025-09-18T07:35:04Z app[0805e6eb61d798] sin [info]NFT Position 3886848 burned successfully on attempt 3. TX: 0xd4da4da97af0e03e36d36cb02da4c0f8a98289a31f8f1c0c71fb13e7df35c13d
2025-09-18T07:35:04Z app[0805e6eb61d798] sin [info]Position for token ID 3886848 has been successfully closed, liquidated, and burned.

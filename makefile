.PHONY: reinstall build-image deploy set-keystore-env-var

IMAGE_NAME := registry.fly.io/apogee:latest

reinstall:
	cargo install --path . --force

build-image:
	docker build -t $(IMAGE_NAME) .
	fly auth docker
	docker push $(IMAGE_NAME)

# Deploy a new Fly machine with the CLI command, using provided token_id, pool_address, and machine_name
# Usage: make deploy token_id=<value> pool_address=<value> machine_name=<name> [stop_loss_price=<value>] [profit_taker_price=<value>]
# Example: make deploy token_id=3883340 pool_address=0x9144A6e8ad6f56db96daC444eB173831660Ba3e5 machine_name=usdc-weth
deploy-static-active: build-image
	@if [ -z "$(token_id)" ] || [ -z "$(pool_address)" ] || [ -z "$(machine_name)" ] || [ -z "$(max_duration_mins)" ]; then \
		echo "Error: Must provide token_id, pool_address, machine_name and max_durations_mins."; \
		echo "Usage: make deploy token_id=<value> pool_address=<value> machine_name=<name> [stop_loss_price=<value>] [profit_taker_price=<value>]"; \
		exit 1; \
	fi
	fly machine run -a apogee --restart no --name $(machine_name) $(IMAGE_NAME) --file-secret /app/keystore/apogee.json=KEYSTORE_JSON -- lp static-rebalancer --token-id $(token_id) --pool-address $(pool_address) $(if $(stop_loss_price),--stop-loss-price $(stop_loss_price)) $(if $(profit_taker_price),--profit-taker-price $(profit_taker_price)) $(if $(max_duration_mins),--max-duration-mins $(max_duration_mins))

deploy-static-inactive: build-image
	@if [ -z "$(chain)" ] [ -z "$(token_id)" ] || [ -z "$(pool_address)" ] || [ -z "$(machine_name)" ]; then \
		echo "Error: Must provide chain, token_id, pool_address, and machine_name."; \
		echo "Usage: make deploy chain=<chain> token_id=<value> pool_address=<value> machine_name=<name> [stop_loss_price=<value>] [profit_taker_price=<value>]"; \
		exit 1; \
	fi
	fly machine run -a apogee --restart no --name $(machine_name) $(IMAGE_NAME) --file-secret /app/keystore/apogee.json=KEYSTORE_JSON -- lp static-inactive-rebalancer --chain $(chain) --token-id $(token_id) --pool-address $(pool_address) $(if $(stop_loss_price),--stop-loss-price $(stop_loss_price)) $(if $(profit_taker_price),--profit-taker-price $(profit_taker_price))

deploy-dynamic: build-image
	@if [ -z "$(chain)" ] [ -z "$(token_id)" ] || [ -z "$(pool_address)" ] || [ -z "$(machine_name)" ]; then \
		echo "Error: Must provide chain, token_id, pool_address, and machine_name."; \
		echo "Usage: make deploy chain=<chain> token_id=<value> pool_address=<value> machine_name=<name> [stop_loss_price=<value>] [profit_taker_price=<value>]"; \
		exit 1; \
	fi
	fly machine run -a apogee --restart no --name $(machine_name) $(IMAGE_NAME) --file-secret /app/keystore/apogee.json=KEYSTORE_JSON -- lp dynamic-rebalancer --chain $(chain) --token-id $(token_id) --pool-address $(pool_address)

set-keystore-env-var:
	fly secrets set KEYSTORE_JSON="$(cat keystore/apogee.json | base64 -w 0)" -a apogee

logs:
	@if [ -z "$(machine)" ]; then \
	echo "Error: Must provide machine number"; \
	echo "Usage: make logs machine=<value>"; \
	exit 1; \
	fi
	fly logs -i $(machine)

console:
	@if [ -z "$(machine)" ]; then \
	echo "Error: Must provide machine number"; \
	echo "Usage: make logs machine=<value>"; \
	exit 1; \
	fi
	fly ssh console -a apogee --machine $(machine)

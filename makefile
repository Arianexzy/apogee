.PHONY: check reinstall image push deploy-static-active deploy-static-inactive deploy-dynamic set-keystore-secret logs console

IMAGE_TAG ?= $(shell git rev-parse --short HEAD)
IMAGE := registry.fly.io/apogee:$(IMAGE_TAG)

check:
	cargo fmt --all -- --check
	cargo clippy --locked --all-targets --all-features -- -D warnings
	cargo test --locked --all-targets

reinstall:
	cargo install --locked --path . --force

image:
	docker build -t $(IMAGE) .

push: image
	fly auth docker
	docker push $(IMAGE)

deploy-static-active: push
	@test -n "$(chain)" && test -n "$(token_id)" && test -n "$(pool_address)" && test -n "$(machine_name)" && test -n "$(max_duration_minutes)" || (echo "Required: chain token_id pool_address machine_name max_duration_minutes" && exit 1)
	fly machine run -a apogee --restart no --name $(machine_name) $(IMAGE) -- strategy static-active --chain $(chain) --token-id $(token_id) --pool-address $(pool_address) --max-duration-minutes $(max_duration_minutes) $(if $(stop_loss_price),--stop-loss-price $(stop_loss_price)) $(if $(profit_taker_price),--profit-taker-price $(profit_taker_price))

deploy-static-inactive: push
	@test -n "$(chain)" && test -n "$(token_id)" && test -n "$(pool_address)" && test -n "$(machine_name)" || (echo "Required: chain token_id pool_address machine_name" && exit 1)
	fly machine run -a apogee --restart no --name $(machine_name) $(IMAGE) -- strategy static-inactive --chain $(chain) --token-id $(token_id) --pool-address $(pool_address) $(if $(stop_loss_price),--stop-loss-price $(stop_loss_price)) $(if $(profit_taker_price),--profit-taker-price $(profit_taker_price))

deploy-dynamic: push
	@test -n "$(chain)" && test -n "$(token_id)" && test -n "$(pool_address)" && test -n "$(machine_name)" || (echo "Required: chain token_id pool_address machine_name" && exit 1)
	fly machine run -a apogee --restart no --name $(machine_name) $(IMAGE) -- strategy dynamic --chain $(chain) --token-id $(token_id) --pool-address $(pool_address)

set-keystore-secret:
	fly secrets set KEYSTORE_JSON="$$(base64 -w 0 keystore/apogee.json)" -a apogee

logs:
	@test -n "$(machine)" || (echo "Required: machine" && exit 1)
	fly logs -i $(machine)

console:
	@test -n "$(machine)" || (echo "Required: machine" && exit 1)
	fly ssh console -a apogee --machine $(machine)

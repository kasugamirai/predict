# Prediction Research Engine — task runner
# Backend: Rust (cargo) · Frontend: Vue 3 (bun)

BACKEND_DIR  := backend
FRONTEND_DIR := frontend

.DEFAULT_GOAL := help

.PHONY: help
help: ## Show available targets
	@grep -E '^[a-zA-Z_-]+:.*?## ' $(MAKEFILE_LIST) | awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[36m%-14s\033[0m %s\n", $$1, $$2}'

.PHONY: install
install: ## Install frontend dependencies
	cd $(FRONTEND_DIR) && bun install

.PHONY: backend
backend: ## Run the backend dev server (127.0.0.1:8787)
	cd $(BACKEND_DIR) && cargo run

.PHONY: frontend
frontend: ## Run the frontend dev server (localhost:5173)
	cd $(FRONTEND_DIR) && bun run dev

.PHONY: dev
dev: ## Run backend and frontend together
	$(MAKE) -j2 backend frontend

.PHONY: build
build: build-backend build-frontend ## Build both ends for release

.PHONY: build-backend
build-backend: ## Build the backend (release)
	cd $(BACKEND_DIR) && cargo build --release

.PHONY: build-frontend
build-frontend: ## Build the frontend (frontend/dist)
	cd $(FRONTEND_DIR) && bun run build

.PHONY: check
check: ## Type-check / lint both ends
	cd $(BACKEND_DIR) && cargo clippy -- -D warnings
	cd $(BACKEND_DIR) && cargo fmt --check
	cd $(FRONTEND_DIR) && bun run build

.PHONY: fmt
fmt: ## Format backend code
	cd $(BACKEND_DIR) && cargo fmt

.PHONY: clean
clean: ## Remove build artifacts
	cd $(BACKEND_DIR) && cargo clean
	rm -rf $(FRONTEND_DIR)/dist

.PHONY: reset-db
reset-db: ## Delete the local SQLite database (irreversible)
	rm -f $(BACKEND_DIR)/predict.db $(BACKEND_DIR)/predict.db-shm $(BACKEND_DIR)/predict.db-wal

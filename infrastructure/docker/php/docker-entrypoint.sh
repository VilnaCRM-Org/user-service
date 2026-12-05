#!/bin/sh
set -e

mkdir -p var/cache var/log

install_dependencies() {
	if [ "$APP_ENV" != 'prod' ] && [ "$APP_ENV" != 'load_test' ]; then
		composer install --prefer-dist --no-progress --no-interaction --ignore-platform-reqs --no-scripts
		return
	fi

	if [ "$APP_ENV" = 'load_test' ]; then
		composer install --prefer-dist --no-dev --optimize-autoloader --no-interaction --ignore-platform-reqs --no-scripts
		return
	fi

	if [ -f vendor/autoload.php ]; then
		return
	fi

	composer install --prefer-dist --no-dev --optimize-autoloader --no-interaction --ignore-platform-reqs --no-scripts
}

if [ "$1" = 'frankenphp' ] || [ "$1" = 'php' ] || [ "$1" = 'bin/console' ]; then
	install_dependencies

	if [ -n "${MONGODB_URL:-}" ] || grep -q '^MONGODB_URL=' .env 2>/dev/null; then
		echo "Waiting for MongoDB to be ready..."
		ATTEMPTS_LEFT_TO_REACH_MONGO=60
		MONGO_PROBE_LOG=$(mktemp)
		until [ $ATTEMPTS_LEFT_TO_REACH_MONGO -eq 0 ]; do
			if php bin/console doctrine:mongodb:mapping:info > /dev/null 2> "$MONGO_PROBE_LOG"; then
				break
			fi
			sleep 1
			ATTEMPTS_LEFT_TO_REACH_MONGO=$((ATTEMPTS_LEFT_TO_REACH_MONGO - 1))
			echo "Still waiting for MongoDB to be ready... Or maybe MongoDB is not reachable. $ATTEMPTS_LEFT_TO_REACH_MONGO attempts left."
		done

		if [ $ATTEMPTS_LEFT_TO_REACH_MONGO -eq 0 ]; then
			echo "MongoDB is not up or not reachable"
			echo "Output of the last probe (a configuration error such as the production secrets guard shows here):"
			cat "$MONGO_PROBE_LOG"
			rm -f "$MONGO_PROBE_LOG"
			exit 1
		else
			echo "MongoDB is now ready and reachable"
			rm -f "$MONGO_PROBE_LOG"
		fi
	fi

	composer run-script auto-scripts --no-interaction
	php bin/console lexik:jwt:generate-keypair --skip-if-exists
	if [ -f config/jwt/private.pem ] && [ -f config/jwt/public.pem ]; then
		chmod 600 config/jwt/private.pem
		chmod 644 config/jwt/public.pem
	fi

fi
exec docker-php-entrypoint "$@"

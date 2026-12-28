#!/bin/sh
# Entry point of the local Kafka broker. It writes throw-away certificates for the TLS listeners,
# creates the topics and the SCRAM user once the broker answers, and runs the broker. Local and test
# stack only; the certificates live in a Docker volume and are never committed.
#
# Files in KAFKA_CERT_DIR: server.pem (key and certificate of the broker), ca.crt (the authority
# that signed it) and other-ca.crt (one that did not, for the refusal test). /tmp/ready appears
# when the set-up is done; the service itself never creates topics.
#
# Environment: KAFKA_EVENTS_TOPIC, KAFKA_SASL_USERNAME, KAFKA_SASL_PASSWORD, KAFKA_CERT_DIR.
set -eu

dir=${KAFKA_CERT_DIR:-/etc/kafka/secrets}
work=$(mktemp -d)
cd "$work"

authority() {
  openssl req -x509 -newkey rsa:2048 -nodes -days 30 -subj "/CN=$1" -keyout "$1.key" -out "$1.crt" \
    -addext 'basicConstraints=critical,CA:TRUE' -addext 'keyUsage=critical,keyCertSign,cRLSign' 2>/dev/null
}

authority ca
authority other-ca
openssl req -newkey rsa:2048 -nodes -subj /CN=kafka -keyout server.key -out server.csr 2>/dev/null
printf '%s\n' 'subjectAltName=DNS:kafka,DNS:localhost,IP:127.0.0.1' 'basicConstraints=CA:FALSE' \
  'extendedKeyUsage=serverAuth' 'keyUsage=critical,digitalSignature,keyEncipherment' >server.ext
openssl x509 -req -in server.csr -CA ca.crt -CAkey ca.key -CAcreateserial -days 30 -extfile server.ext \
  -out server.crt 2>/dev/null
cat server.key server.crt >"$dir/server.pem"
cp ca.crt other-ca.crt "$dir/"
chmod 644 "$dir/server.pem" "$dir/ca.crt" "$dir/other-ca.crt"
cd /
rm -rf "$work"


broker=localhost:9092
bin=/opt/kafka/bin

set_up() {
  until "$bin/kafka-topics.sh" --bootstrap-server "$broker" --list >/dev/null 2>&1; do
    sleep 2
  done
  for topic in "$KAFKA_EVENTS_TOPIC" "$KAFKA_EVENTS_TOPIC.retry" "$KAFKA_EVENTS_TOPIC.dlq"; do
    "$bin/kafka-topics.sh" --bootstrap-server "$broker" --create --if-not-exists --topic "$topic" \
      --partitions 3 --replication-factor 1
  done
  "$bin/kafka-configs.sh" --bootstrap-server "$broker" --alter --entity-type users \
    --entity-name "$KAFKA_SASL_USERNAME" --add-config "SCRAM-SHA-512=[password=$KAFKA_SASL_PASSWORD]" >/dev/null
  touch /tmp/ready
}

rm -f /tmp/ready
set_up &
exec /etc/kafka/docker/run

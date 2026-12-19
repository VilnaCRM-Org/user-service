#!/usr/bin/env bash
# Create the topics of a topics file on a Kafka broker, if they do not exist.
#
# Usage: kafka-init.sh
# Reads KAFKA_BOOTSTRAP_SERVERS (default kafka:9092), TOPICS_FILE (default deploy/kafka/topics.yaml), REPLICATION_FACTOR
# (default 1) and KAFKA_BIN (default /opt/kafka/bin). The file lists `- name: <topic>` lines, each followed by
# `partitions: <n>` and any number of `<config>: <value>` lines (a trailing `# comment` is ignored). A topic that exists
# is left as it is. Ends by describing every topic, and fails if one is missing.
# Exit status: 0 every topic exists; 1 a topic could not be created or is missing; 2 usage or an unreadable file.
set -euo pipefail

servers=${KAFKA_BOOTSTRAP_SERVERS:-kafka:9092}
file=${TOPICS_FILE:-deploy/kafka/topics.yaml}
replication=${REPLICATION_FACTOR:-1}
bin=${KAFKA_BIN:-/opt/kafka/bin}

[ -r "$file" ] || { echo "kafka-init.sh: cannot read ${file}" >&2; exit 2; }

# One line per topic: name, partitions, then the configs as `key=value` pairs.
plan=$(awk '
  function flush() { if (name != "") print name "|" partitions "|" configs }
  { sub(/[[:space:]]*#.*/, "") }
  /^[[:space:]]*- name:/ { flush(); name = $0; sub(/^[^:]*:[[:space:]]*/, "", name); partitions = 1; configs = ""; next }
  name != "" && /^[[:space:]]+[A-Za-z][A-Za-z0-9._-]*:[[:space:]]*[^[:space:]]/ {
    key = $1; sub(/:$/, "", key); value = $2
    if (key == "partitions") partitions = value
    else configs = configs (configs == "" ? "" : ",") key "=" value
  }
  END { flush() }
' "$file")
[ -n "$plan" ] || { echo "kafka-init.sh: ${file} lists no topic" >&2; exit 2; }

while IFS='|' read -r name partitions configs; do
  args=(--bootstrap-server "$servers" --create --if-not-exists --topic "$name" --partitions "$partitions" --replication-factor "$replication")
  if [ -n "$configs" ]; then
    IFS=',' read -ra pairs <<<"$configs"
    for pair in "${pairs[@]}"; do args+=(--config "$pair"); done
  fi
  "$bin/kafka-topics.sh" "${args[@]}" || { echo "kafka-init.sh: could not create ${name}" >&2; exit 1; }
done <<<"$plan"

existing=$("$bin/kafka-topics.sh" --bootstrap-server "$servers" --list)
while IFS='|' read -r name _; do
  grep -Fxq "$name" <<<"$existing" || { echo "kafka-init.sh: ${name} is missing after creation" >&2; exit 1; }
  echo "kafka-init.sh: ${name} ready"
done <<<"$plan"

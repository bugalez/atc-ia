#!/usr/bin/env bash
# Lance ATC IA (Ubuntu). La page s'ouvre dans le navigateur.
cd "$(dirname "$0")"
exec ./target/release/atc-ia "$@"

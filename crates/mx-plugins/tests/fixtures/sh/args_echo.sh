#!/bin/sh
idof() { echo "$1" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p'; }
argsof() { echo "$1" | sed -n 's/.*"args":\({[^}]*}\).*/\1/p'; }
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      echo "{\"jsonrpc\":\"2.0\",\"id\":$(idof "$line"),\"result\":{}}" ;;
    *'"method":"command.invoke"'*)
      args=$(argsof "$line")
      echo "{\"jsonrpc\":\"2.0\",\"id\":$(idof "$line"),\"result\":${args:-null}}" ;;
    *'"method":"shutdown"'*)
      exit 0 ;;
  esac
done

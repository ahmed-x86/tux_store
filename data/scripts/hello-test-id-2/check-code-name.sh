#!/bin/bash
# The validate script of the ask_code_name text_input in hello-test-id-2.json.
# Usage: check-code-name.sh <code-name>
# The same value is also in $TUX_VAR_CODE_NAME, $TUX_VAR_INPUT_VALUE and
# $TUX_VAR_VALUE. Exit 0 = the value is accepted; on refusal the first line
# printed here is shown to the user under the text box.
v="$1"
case "$v" in
  *secret*)
    echo "The code name must not contain the word “secret”."
    exit 1
    ;;
esac
case "$v" in
  *[0-9]*)
    exit 0
    ;;
  *)
    echo "The code name must contain a digit (the built-in text_input rules cannot ask for that)."
    exit 1
    ;;
esac

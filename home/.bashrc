#
# ~/.bashrc
#

# If not running interactively, don't do anything
[[ $- != *i* ]] && return

alias ls='ls --color=auto'
alias grep='grep --color=auto'
PS1='[\u@\h \W]\$ '

export PATH=$PATH:$HOME/.spicetify

[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"

# opencode
export PATH=$HOME/.opencode/bin:$PATH

export PATH="$HOME/.local/bin:$PATH"


# Added by Antigravity CLI installer

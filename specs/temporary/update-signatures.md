# Temporary — Signed updates

Waiting for a decision by the owner.

## Problem

An update is compared with the checksum GitHub lists. That catches damaged downloads, but whoever takes over the GitHub account can publish a file with a matching checksum.

## What does not help

A signing key stored as a GitHub secret. The same account can change the workflow and use or read the key.

## What helps

A key that only exists on the owner's PC:

1. The owner creates a key pair once. The public key is built into the app, the private key never leaves the PC and needs a backup.
2. After the release workflow has run, the owner signs the two files with one command, which uploads the signatures to the release.
3. The app refuses a file without a valid signature and links to the release page instead.

Losing the key means that installed apps can no longer update themselves. Every release gets one more manual step.

A Windows code signing certificate is separate. It removes the "unknown publisher" warning and costs money every year.

## Until then

Two-factor sign-in on the GitHub account is the protection.

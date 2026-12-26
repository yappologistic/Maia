# Security

## Telling about a hole

Please tell it in private: open the **Security** tab of the repository and choose **Report a
vulnerability**. If GitHub does not offer that there, open an issue that says only that you have found
one, without what or where, and you will be answered with a way to send it.

Do not put the details into a public issue, a pull request or a comment.

## What counts

Maia moves and deletes files, opens files that strangers made and runs other programs on them. These
matter most:

- a file, a name, an archive, a repository or a network share that makes Maia run something, write
  outside of where it was told to, or contact a server it should not;
- a way for one user of a computer to make Maia change another's files, or to get at more rights than
  they have;
- a password or token that ends up in a file, a log, a command line or a request to the wrong server;
- a question that protects files, such as the one before deleting for good, that can be got around.

## What to write

- Maia's version (`maia --version`), the distribution, and Wayland or X11;
- what somebody could do with it, and what they need for that;
- the steps, with a small file or folder to try it on where that helps;
- nothing personal: check logs and pictures first.

## What happens then

One person looks after Maia, as time allows. Expect a first answer in about a week. Please leave a
reasonable time for the repair before you publish anything. You are named in the notes if you like.

Only the newest release is repaired.

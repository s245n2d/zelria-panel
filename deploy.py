import os
import posixpath
import paramiko

REMOTE_HOST = '192.168.0.149'
REMOTE_USER = 'sdj'
REMOTE_PASS = 'nakadashi0721'
REMOTE_DIR = '/home/sdj/ZelriaEngine'
LOCAL_DIR = os.path.abspath('.')

def main():
    print(f"Connecting to {REMOTE_USER}@{REMOTE_HOST}...")
    ssh = paramiko.SSHClient()
    ssh.set_missing_host_key_policy(paramiko.AutoAddPolicy())
    ssh.connect(REMOTE_HOST, username=REMOTE_USER, password=REMOTE_PASS, timeout=15)
    sftp = ssh.open_sftp()

    # Upload src and Cargo.toml
    for root, dirs, files in os.walk(LOCAL_DIR):
        # Ignore git, target, etc.
        rel_path = os.path.relpath(root, LOCAL_DIR)
        parts = rel_path.split(os.sep)
        if any(p in ['.git', 'target', '.gemini', '.idea', '.vscode'] for p in parts):
            continue

        remote_root = posixpath.join(REMOTE_DIR, rel_path.replace(os.sep, '/')).replace('/./', '/').rstrip('.')
        
        # Ensure remote dir exists
        try:
            sftp.stat(remote_root)
        except IOError:
            print(f"Creating remote directory: {remote_root}")
            try:
                ssh.exec_command(f'mkdir -p "{remote_root}"')
            except Exception as e:
                pass

        for f in files:
            if f.endswith(('.rs', '.toml', '.json', '.lock')):
                local_file = os.path.join(root, f)
                remote_file = posixpath.join(remote_root, f)
                print(f"Uploading: {rel_path}/{f} -> {remote_file}")
                sftp.put(local_file, remote_file)

    sftp.close()

    print("\n--- Compiling release binary on remote server ---")
    cmd = (
        'source $HOME/.cargo/env 2>/dev/null; '
        'export PATH=$HOME/.cargo/bin:$PATH; '
        f'cd {REMOTE_DIR} && '
        'cargo build --release && '
        f'echo "{REMOTE_PASS}" | sudo -S systemctl restart zelria.service && '
        'systemctl status zelria.service --no-pager'
    )
    stdin, stdout, stderr = ssh.exec_command(cmd, get_pty=True)
    for line in iter(stdout.readline, ""):
        print(line, end="")

    ssh.close()
    print("\nDeployment and service restart finished successfully!")

if __name__ == '__main__':
    main()

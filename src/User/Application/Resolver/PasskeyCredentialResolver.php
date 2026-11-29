<?php

declare(strict_types=1);

namespace App\User\Application\Resolver;

use App\User\Domain\Collection\PasskeyCredentialCollection;
use App\User\Domain\Entity\PasskeyCredential;
use App\User\Domain\Repository\PasskeyCredentialRepositoryInterface;
use Psr\Log\LoggerInterface;
use Symfony\Component\HttpKernel\Exception\ConflictHttpException;
use Symfony\Component\HttpKernel\Exception\UnauthorizedHttpException;
use Throwable;

final readonly class PasskeyCredentialResolver
{
    private const ROLLBACK_FAILURE_MESSAGE =
        'Passkey credential rollback failed after post-save failure.';

    public function __construct(
        private PasskeyCredentialRepositoryInterface $credentialRepository,
        private LoggerInterface $logger
    ) {
    }

    public function findByUserId(string $userId): PasskeyCredentialCollection
    {
        return $this->credentialRepository->findByUserId($userId);
    }

    public function resolveForUser(string $credentialId, string $userId): PasskeyCredential
    {
        return $this->resolveForOptionalUser($credentialId, $userId);
    }

    public function resolveForOptionalUser(string $credentialId, ?string $userId): PasskeyCredential
    {
        $storedCredential = $this->credentialRepository->findByCredentialId($credentialId);

        if (
            !$storedCredential instanceof PasskeyCredential
            || $userId === null
            || $userId === ''
            || $storedCredential->getUserId() !== $userId
        ) {
            throw new UnauthorizedHttpException('Bearer', 'Invalid passkey credential.');
        }

        return $storedCredential;
    }

    public function saveUnique(PasskeyCredential $credential): void
    {
        try {
            $this->credentialRepository->save($credential);
        } catch (Throwable $exception) {
            if ($this->credentialRepository->existsByCredentialId($credential->getCredentialId())) {
                throw new ConflictHttpException(
                    'Passkey credential is already registered.',
                    $exception
                );
            }

            throw $exception;
        }
    }

    /**
     * @template TResult of object
     *
     * @param callable(): TResult $afterSave
     *
     * @return TResult
     */
    public function saveUniqueAndRun(PasskeyCredential $credential, callable $afterSave): object
    {
        $this->saveUnique($credential);

        try {
            return $afterSave();
        } catch (Throwable $exception) {
            $this->rollbackCredential($credential, $exception);

            throw $exception;
        }
    }

    public function delete(PasskeyCredential $credential): void
    {
        $this->credentialRepository->delete($credential);
    }

    private function rollbackCredential(
        PasskeyCredential $credential,
        Throwable $originalFailure
    ): void {
        try {
            $this->delete($credential);
        } catch (Throwable $rollbackFailure) {
            $this->logger->error(self::ROLLBACK_FAILURE_MESSAGE, [
                'credential_id' => $credential->getCredentialId(),
                'exception' => $originalFailure,
                'rollback_exception' => $rollbackFailure,
            ]);
        }
    }
}

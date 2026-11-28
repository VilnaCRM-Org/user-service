<?php

declare(strict_types=1);

namespace App\OAuth\Infrastructure\Repository;

use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Repository\UnlinkedSocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\Bundle\MongoDBBundle\Repository\ServiceDocumentRepository;
use Doctrine\ODM\MongoDB\DocumentManager;
use Throwable;

/**
 * @extends ServiceDocumentRepository<UnlinkedSocialIdentity>
 *
 * @psalm-suppress UnusedClass - Used via dependency injection
 */
final class MongoDBUnlinkedSocialIdentityRepository extends ServiceDocumentRepository implements
    UnlinkedSocialIdentityRepositoryInterface
{
    private const DUPLICATE_KEY_ERROR_CODE = 11000;

    public function __construct(
        private readonly DocumentManager $documentManager,
        ManagerRegistry $registry,
    ) {
        parent::__construct($registry, UnlinkedSocialIdentity::class);
    }

    #[\Override]
    public function save(UnlinkedSocialIdentity $unlinkedSocialIdentity): void
    {
        try {
            $this->documentManager->persist($unlinkedSocialIdentity);
            $this->documentManager->flush();
        } catch (Throwable $error) {
            $this->documentManager->detach($unlinkedSocialIdentity);

            // Upsert semantics: the tombstone of this provider account already exists.
            if (!$this->isDuplicateKeyError($error)) {
                throw $error;
            }
        }
    }

    #[\Override]
    public function findByUserAndProviderAccount(
        string $userId,
        OAuthProvider $provider,
        string $providerId,
    ): ?UnlinkedSocialIdentity {
        return $this->findOneBy([
            'userId' => $userId,
            'provider' => (string) $provider,
            'providerId' => $providerId,
        ]);
    }

    #[\Override]
    public function delete(UnlinkedSocialIdentity $unlinkedSocialIdentity): void
    {
        $this->documentManager->remove($unlinkedSocialIdentity);
        $this->documentManager->flush();
    }

    private function isDuplicateKeyError(Throwable $error): bool
    {
        return $error->getCode() === self::DUPLICATE_KEY_ERROR_CODE
            || str_contains($error->getMessage(), 'E11000');
    }
}

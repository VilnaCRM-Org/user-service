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
 */
final class MongoDBUnlinkedSocialIdentityRepository extends ServiceDocumentRepository implements
    UnlinkedSocialIdentityRepositoryInterface
{
    private const TOMBSTONE_INDEX = 'user_id_1_provider_1_provider_id_1';

    public function __construct(
        private readonly DocumentManager $documentManager,
        ManagerRegistry $registry,
    ) {
        parent::__construct($registry, UnlinkedSocialIdentity::class);
    }

    /**
     * Upsert semantics: when a tombstone for the same user and provider
     * account already exists, it is kept and the new record is discarded
     * without error, so the stored `unlinkedAt` is the one of the first unlink.
     */
    #[\Override]
    public function save(UnlinkedSocialIdentity $unlinkedSocialIdentity): void
    {
        try {
            $this->documentManager->persist($unlinkedSocialIdentity);
            $this->documentManager->flush();
        } catch (Throwable $error) {
            $this->documentManager->detach($unlinkedSocialIdentity);

            if (!$this->isDuplicateTombstone($error)) {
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

    /**
     * Only the unique index of the tombstone itself counts: any other
     * duplicate-key failure of the flush is a real error.
     */
    private function isDuplicateTombstone(Throwable $error): bool
    {
        return str_contains($error->getMessage(), self::TOMBSTONE_INDEX);
    }
}

<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Factory;

use App\User\Application\Transformer\PasskeyEncodingTransformer;
use App\User\Domain\Entity\PasskeyCredential;
use Webauthn\PublicKeyCredentialDescriptor;

final readonly class PasskeyCredentialDescriptorFactory
{
    private const CREDENTIAL_TYPE_PUBLIC_KEY = 'public-key';

    public function __construct(private PasskeyEncodingTransformer $encoding)
    {
    }

    /**
     * @param iterable<PasskeyCredential> $credentials
     *
     * @return list<PublicKeyCredentialDescriptor>
     */
    public function createDescriptors(iterable $credentials): array
    {
        $descriptors = [];
        foreach ($credentials as $credential) {
            $descriptors[] = $this->createDescriptor($credential);
        }

        return $descriptors;
    }

    private function createDescriptor(PasskeyCredential $credential): PublicKeyCredentialDescriptor
    {
        return new PublicKeyCredentialDescriptor(
            self::CREDENTIAL_TYPE_PUBLIC_KEY,
            $this->encoding->decode($credential->getCredentialId())
        );
    }
}

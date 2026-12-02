<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Factory;

use App\User\Application\DTO\VerifiedPasskeyCredential;
use App\User\Application\Transformer\PasskeyEncodingTransformer;
use App\User\Infrastructure\Converter\PasskeyJsonConverterInterface;
use Webauthn\CredentialRecord;

/**
 * @psalm-api
 */
final readonly class PasskeyVerifiedCredentialFactory
{
    public function __construct(
        private PasskeyEncodingTransformer $encoding,
        private PasskeyJsonConverterInterface $jsonConverter
    ) {
    }

    public function create(CredentialRecord $credentialRecord): VerifiedPasskeyCredential
    {
        return new VerifiedPasskeyCredential(
            $this->encoding->encode($credentialRecord->publicKeyCredentialId),
            $this->jsonConverter->encodeCredentialRecord($credentialRecord)
        );
    }
}
